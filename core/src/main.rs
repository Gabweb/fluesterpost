//! Speech core of Flüsterpost. The part of the system (shortcut, text field, preview) starts it and talks to it with one
//! line of JSON for each message, see README.md, "Core".
mod engine;
mod helper;
mod microphone;
mod model;
mod sandbox;
mod text;

use helper::Engine;
use microphone::{Microphone, RATE};
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const USAGE: &str = "fluesterpost-core [--model-folder FOLDER] [--recorder PROGRAM] [--threads 4]";
/// The longest recording.
const MOST: usize = 600 * RATE;
/// How often to look for a model that is missing.
const LOOK: Duration = Duration::from_secs(2);
/// An engine without a final text after this time hangs.
const PATIENCE: Duration = Duration::from_secs(60);

enum Command {
    Start(u64),
    Stop,
    Cancel,
    DeleteDownload,
}

enum Event {
    Command(Command),
    /// 16-bit samples.
    Sound {
        id: u64,
        samples: Vec<u8>,
    },
    SoundEnd {
        id: u64,
        error: Option<String>,
    },
    Engine {
        number: u64,
        message: Value,
    },
    EngineGone {
        number: u64,
    },
    /// Nobody talks to the core any more.
    Closed,
}

struct Options {
    folder: PathBuf,
    recorder: Option<String>,
    threads: usize,
}

fn options() -> Result<Options> {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|path| !path.is_empty()).map(PathBuf::from);
    let data = data.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")));
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(4);
    let mut options = Options { folder: data.unwrap_or_default().join("fluesterpost"), recorder: None, threads };
    let mut args = std::env::args().skip(1);
    while let Some(name) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match name.as_str() {
            "--model-folder" => options.folder = value.into(),
            "--recorder" => options.recorder = Some(value),
            "--threads" => options.threads = value.parse()?,
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}

fn say(news: Value) {
    let mut out = std::io::stdout().lock();
    // If nobody reads any more, the input ends too, and with it the program.
    let _ = writeln!(out, "{news}").and_then(|()| out.flush());
}

fn read_commands(events: &Sender<Event>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let message: Value = serde_json::from_str(&line).unwrap_or_default();
        let command = match message["command"].as_str() {
            Some("start") => Command::Start(message["id"].as_u64().unwrap_or_default()),
            Some("stop") => Command::Stop,
            Some("cancel") => Command::Cancel,
            Some("delete-download") => Command::DeleteDownload,
            _ => {
                eprintln!("unknown command: {line}");
                continue;
            }
        };
        if events.send(Event::Command(command)).is_err() {
            return;
        }
    }
    let _ = events.send(Event::Closed);
}

struct Recording {
    id: u64,
    microphone: Microphone,
    heard: bool,
    /// All sound is recorded. The final text must come before this time.
    until: Option<Instant>,
}

struct Core {
    options: Options,
    events: Sender<Event>,
    store: model::Store,
    engine: Option<Engine>,
    /// Counts the engines: an old one can still have messages.
    number: u64,
    ready: bool,
    recording: Option<Recording>,
}

impl Core {
    /// Starts the engine, if the model is there.
    fn launch(&mut self) {
        let Some(packed) = self.store.look(&mut say) else { return };
        self.number += 1;
        model::warm_up(packed.clone());
        match Engine::launch(self.number, &packed, self.options.threads, self.events.clone()) {
            Ok(engine) => self.engine = Some(engine),
            Err(error) => eprintln!("engine: {error}"),
        }
    }

    fn gone(&mut self) {
        self.engine = None;
        if !std::mem::take(&mut self.ready) {
            self.store.reject(&mut say);
        }
        if let Some(recording) = self.recording.take() {
            say(json!({"event": "error", "id": recording.id, "message": "the speech engine stopped"}));
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Start(id) => {
                self.cancel();
                if let Err(error) = self.start(id) {
                    say(json!({"event": "error", "id": id, "message": error.to_string()}));
                }
            }
            Command::Stop => {
                if let Some(recording) = &self.recording {
                    recording.microphone.stop();
                }
            }
            Command::Cancel => self.cancel(),
            Command::DeleteDownload => {
                if let Err(error) = self.store.delete_download() {
                    say(json!({"event": "error", "id": 0, "message": error.to_string()}));
                }
            }
        }
    }

    fn start(&mut self, id: u64) -> Result<()> {
        let engine = self.engine.as_mut().filter(|_| self.ready).ok_or("the speech engine starts, try again")?;
        let microphone = Microphone::open(self.options.recorder.as_deref(), id, MOST, self.events.clone())?;
        model::warm_up(self.store.packed());
        engine.start(id);
        self.recording = Some(Recording { id, microphone, heard: false, until: None });
        Ok(())
    }

    fn cancel(&mut self) {
        if self.recording.take().is_some()
            && let Some(engine) = &mut self.engine
        {
            engine.cancel();
        }
    }

    fn sound(&mut self, id: u64, samples: &[u8]) {
        let Some(recording) = self.recording.as_mut().filter(|r| r.id == id) else { return };
        if !std::mem::replace(&mut recording.heard, true) {
            say(json!({"event": "recording", "id": id}));
        }
        say(json!({"event": "level", "id": id, "value": microphone::level(samples)}));
        if let Some(engine) = &mut self.engine {
            engine.sound(samples);
        }
    }

    fn sound_end(&mut self, id: u64, error: Option<String>) {
        let Some(recording) = self.recording.as_mut().filter(|r| r.id == id) else { return };
        // With an error in the middle, the text until then is still worth something.
        if let Some(error) = error.filter(|_| !recording.heard) {
            self.cancel();
            say(json!({"event": "error", "id": id, "message": error}));
        } else if let Some(engine) = &mut self.engine {
            recording.until = Some(Instant::now() + PATIENCE);
            engine.end();
        }
    }

    /// Passes on only the fields that belong to a message, for the recording that runs, and only plain text.
    fn heard(&mut self, message: &Value) {
        if message["event"] == "ready" {
            self.ready = true;
            self.store.say("ready", "", &mut say);
            return;
        }
        let Some(recording) = self.recording.as_ref().filter(|r| message["id"] == r.id) else { return };
        let part = |name: &str| text::without_control(message[name].as_str().unwrap_or_default());
        if message["event"] == "partial" {
            say(json!({"event": "partial", "id": recording.id, "settled": part("settled"), "open": part("open")}));
        } else if message["event"] == "final" && recording.until.is_some() {
            say(json!({"event": "final", "id": recording.id, "text": text::one_line(&part("text"))}));
            self.recording = None;
        }
    }

    /// Waits for the next event, but not longer than something can be due.
    fn next(&self, events: &Receiver<Event>) -> Option<Event> {
        let until = self.recording.as_ref().and_then(|r| r.until);
        let wait = match (until, &self.engine) {
            (Some(until), _) => until.saturating_duration_since(Instant::now()),
            (None, None) => LOOK,
            (None, Some(_)) => return Some(events.recv().unwrap_or(Event::Closed)),
        };
        match events.recv_timeout(wait) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Event::Closed),
        }
    }

    fn run(mut self, events: &Receiver<Event>) {
        loop {
            if self.engine.is_none() {
                self.launch();
            }
            match self.next(events) {
                Some(Event::Closed) => return,
                Some(Event::Command(command)) => self.command(command),
                Some(Event::Sound { id, samples }) => self.sound(id, &samples),
                Some(Event::SoundEnd { id, error }) => self.sound_end(id, error),
                Some(Event::Engine { number, message }) if number == self.number => self.heard(&message),
                Some(Event::EngineGone { number }) if number == self.number => self.gone(),
                Some(Event::Engine { .. } | Event::EngineGone { .. }) => {}
                None if self.recording.as_ref().is_some_and(|r| r.until.is_some()) => self.gone(),
                None => {}
            }
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["pack", from, to] => return engine::pack(Path::new(from), Path::new(to)),
        ["engine", packed, threads] => return engine::run(Path::new(packed), threads.parse()?),
        _ => {}
    }
    let options = options()?;
    sandbox::begin()?;
    // Before the first thread: each later one, and each program that it starts, inherits it.
    sandbox::block_network()?;
    let (sender, events) = channel();
    let commands = sender.clone();
    std::thread::spawn(move || read_commands(&commands));
    let store = model::Store::new(options.folder.clone(), &model::LARGE)?;
    let core = Core { options, events: sender, store, engine: None, number: 0, ready: false, recording: None };
    core.run(&events);
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("fluesterpost-core: {error}");
        std::process::exit(1);
    }
}
