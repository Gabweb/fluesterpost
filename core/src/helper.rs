//! Starts the tasks with Quill as processes of their own.
use crate::Event;
use crate::engine::{self, frame};
use serde_json::Value;
use std::io::{BufRead, BufReader, Error, Read, Result, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Sender;

/// A longer line can not be a text of a recording.
const MOST_LINE: u64 = 1 << 20;

/// This program again, also after an update replaced its file. It gets no environment.
fn task(name: &str) -> Command {
    let mut command = Command::new("/proc/self/exe");
    command.arg(name).env_clear().current_dir("/");
    command
}

pub fn pack(from: &Path, to: &Path) -> Result<()> {
    let run =
        task("pack").arg(from).arg(to).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output()?;
    match run.status.success() && to.exists() {
        true => Ok(()),
        false => Err(Error::other(String::from_utf8_lossy(&run.stderr).trim().to_string())),
    }
}

pub struct Engine {
    child: Child,
    input: ChildStdin,
}

impl Engine {
    /// Its messages come as `Event::Engine`, its end as `Event::EngineGone`, both with this number.
    pub fn launch(number: u64, packed: &Path, threads: usize, events: Sender<Event>) -> Result<Engine> {
        let mut child =
            task("engine").arg(packed).arg(threads.to_string()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(Error::other("no connection to the engine"));
        };
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let read = output.by_ref().take(MOST_LINE).read_until(b'\n', &mut line);
                let message = match read {
                    Ok(1..) if line.ends_with(b"\n") => serde_json::from_slice::<Value>(&line).ok(),
                    _ => None,
                };
                let Some(message) = message else { break };
                if events.send(Event::Engine { number, message }).is_err() {
                    return;
                }
            }
            let _ = events.send(Event::EngineGone { number });
        });
        Ok(Engine { child, input })
    }

    fn send(&mut self, kind: u8, bytes: &[u8]) {
        // If it is gone, `Event::EngineGone` comes.
        let _ = self.input.write_all(&frame(kind, bytes));
    }

    pub fn start(&mut self, id: u64) {
        self.send(engine::START, &id.to_le_bytes());
    }

    pub fn sound(&mut self, samples: &[u8]) {
        self.send(engine::SOUND, samples);
    }

    pub fn end(&mut self) {
        self.send(engine::END, &[]);
    }

    pub fn cancel(&mut self) {
        self.send(engine::CANCEL, &[]);
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
