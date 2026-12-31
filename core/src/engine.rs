//! The process with Quill: sound comes in on the standard input, text goes out on the standard output. It has no rights, see
//! sandbox.rs, thus the core checks all that comes from here.
//!
//! Input: frames with a kind (1 byte), the number of bytes (4, little-endian) and the bytes. Output: lines of JSON.
use crate::sandbox::{self, Access};
use crate::text;
use quill::kernels::Format;
use quill::live::{Call, Ear, Steps};
use quill::{Model, Request, Result, Session};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

/// A new recording; 8 bytes: its number.
pub const START: u8 = 0;
/// Samples: 16 bits, 16 kHz, mono.
pub const SOUND: u8 = 1;
/// No more sound: the final text, please.
pub const END: u8 = 2;
/// Drop the recording.
pub const CANCEL: u8 = 3;

const MOST_BYTES: usize = 1 << 20;

pub fn frame(kind: u8, bytes: &[u8]) -> Vec<u8> {
    [&[kind], (bytes.len() as u32).to_le_bytes().as_slice(), bytes].concat()
}

/// Early words each 0.96 s, and at the end one more look at the complete sound.
fn steps() -> Steps {
    Steps { words: true, peek: 12, whole: true, ..Steps::default() }
}

/// The task `pack`: makes 8-bit weights for this CPU from the original files, in the same folder.
pub fn pack(from: &Path, to: &Path) -> Result<()> {
    sandbox::begin()?;
    sandbox::only_files(&Access::Folder(to.parent().ok_or("no folder")?))?;
    sandbox::only_work(true)?;
    Model::pack(from, Format::Q8, to)
}

/// The task `engine`: works until the input ends.
pub fn run(packed: &Path, threads: usize) -> Result<()> {
    sandbox::begin()?;
    sandbox::only_files(&Access::ReadFile(packed))?;
    let model = Model::open(packed, Format::Q8)?;
    sandbox::only_files(&Access::Nothing)?;
    sandbox::only_work(false)?;

    let (sender, events) = channel();
    std::thread::spawn(move || {
        if let Err(error) = read(&sender) {
            eprintln!("engine: {error}");
        }
    });
    let mut session = Session::new(&model, threads);
    say(json!({"event": "ready"}));
    let mut recording: Option<Recording> = None;
    while let Some(event) = next(&events, recording.as_ref().is_some_and(Recording::busy)) {
        match (event, &mut recording) {
            (Event::Start(id), _) => {
                // The language is detected. Clean: no "um" and no repeated words.
                let request = Request { language: None, clean: true };
                let call = Call::new(&model, &request, steps())?;
                recording = Some(Recording { id, call, pause: None, shown: Default::default() });
            }
            (Event::Cancel, _) => recording = None,
            (Event::Sound(samples, resumed), Some(recording)) => recording.hear(&samples, resumed),
            (Event::End, Some(ended)) => {
                let text = ended.call.finish(&mut session);
                say(json!({"event": "final", "id": ended.id, "text": text}));
                recording = None;
            }
            (Event::Idle, Some(recording)) => recording.work(&mut session),
            (Event::Sound(..) | Event::End | Event::Idle, None) => {}
        }
    }
    Ok(())
}

enum Event {
    Start(u64),
    /// The flag is set when the person goes on after a pause.
    Sound(Vec<f32>, Arc<AtomicBool>),
    End,
    Cancel,
    /// Nothing came in: time for the work that waits.
    Idle,
}

/// The next event, or nothing at the end of the input.
fn next(events: &Receiver<Event>, busy: bool) -> Option<Event> {
    if !busy {
        return events.recv().ok();
    }
    match events.try_recv() {
        Ok(event) => Some(event),
        Err(TryRecvError::Empty) => Some(Event::Idle),
        Err(TryRecvError::Disconnected) => None,
    }
}

fn read(events: &Sender<Event>) -> Result<()> {
    let mut input = std::io::stdin().lock();
    let (mut ear, mut resumed) = (Ear::new(&steps()), Arc::<AtomicBool>::default());
    let mut head = [0; 5];
    loop {
        match input.read_exact(&mut head) {
            Err(error) if error.kind() == ErrorKind::UnexpectedEof => return Ok(()),
            other => other?,
        }
        let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
        if length > MOST_BYTES {
            return Err(format!("a frame of {length} bytes").into());
        }
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes)?;
        let event = match head[0] {
            START => {
                (ear, resumed) = (Ear::new(&steps()), Arc::default());
                Event::Start(u64::from_le_bytes(bytes.as_slice().try_into()?))
            }
            SOUND => {
                let pairs = bytes.as_chunks::<2>().0;
                let samples: Vec<f32> =
                    pairs.iter().map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32768.).collect();
                // Work for a pause becomes useless when the person goes on. The flag of that pause stops it.
                if ear.resumed(&samples) {
                    resumed.store(true, Ordering::Relaxed);
                    resumed = Arc::default();
                }
                Event::Sound(samples, resumed.clone())
            }
            END => Event::End,
            CANCEL => {
                resumed.store(true, Ordering::Relaxed);
                Event::Cancel
            }
            kind => return Err(format!("a frame of kind {kind}").into()),
        };
        if events.send(event).is_err() {
            return Ok(());
        }
    }
}

struct Recording<'a> {
    id: u64,
    call: Call<'a>,
    /// The flag of the last sound, while the person pauses and nobody has prepared the final text.
    pause: Option<Arc<AtomicBool>>,
    shown: (String, String),
}

impl<'a> Recording<'a> {
    fn busy(&self) -> bool {
        self.pause.is_some() || self.call.too_long() || self.call.due()
    }

    fn hear(&mut self, samples: &[f32], resumed: Arc<AtomicBool>) {
        let begins = self.call.push(samples);
        let lasts = self.pause.is_some() && self.call.in_pause();
        self.pause = (begins || lasts).then_some(resumed);
    }

    /// One piece of the work that waits. New sound comes first, thus the pieces are small.
    fn work(&mut self, session: &mut Session<'a>) {
        if self.call.too_long() {
            self.call.cut(session);
        } else if let Some(resumed) = self.pause.take() {
            self.prepare(&resumed, session);
        } else if let Some(early) = self.call.early(session) {
            let now = (early.settled, text::open_words(&early.open).to_string());
            if now != self.shown {
                say(json!({"event": "partial", "id": self.id, "settled": now.0, "open": now.1}));
                self.shown = now;
            }
        }
    }

    /// Computes the final text in a pause. It is ready then if the person stops, and dropped if the person goes on.
    fn prepare(&mut self, resumed: &AtomicBool, session: &mut Session<'a>) {
        // Early words that begin again after a pause need this text in each case.
        let never = AtomicBool::new(false);
        let stop = if self.call.stale() { &never } else { resumed };
        let mut job = self.call.job(session, stop);
        while let Some(done) = job.take().and_then(|job| job.run(session, stop)) {
            if !self.call.keep(done) {
                job = self.call.next_job(session);
            }
        }
    }
}

fn say(news: Value) {
    let mut out = std::io::stdout().lock();
    // If nobody reads any more, the input ends too.
    let _ = writeln!(out, "{news}").and_then(|()| out.flush());
}
