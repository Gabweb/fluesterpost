//! Records with a program of the system: raw samples, 16 bits, 16 kHz, mono, on its standard output.
use crate::Event;
use std::io::{Error, ErrorKind, Read, Result};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

/// Samples in a second.
pub const RATE: usize = 16_000;
/// Record a little longer: the shortcut often comes before the last word is out.
const TAIL: usize = RATE / 4;
/// 0.1 s.
const CHUNK: usize = RATE / 10;

/// PipeWire is the sound system of Ubuntu. "-" is the standard output.
const PIPEWIRE: &[&str] =
    &["--rate=16000", "--channels=1", "--format=s16", "--latency=50ms", "--media-role=Communication", "-"];
/// For systems that have only the tools of PulseAudio.
const PULSE: &[&str] = &["--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=50"];

fn spawn(program: &str, options: &[&str]) -> Result<Child> {
    Command::new(program).args(options).stdin(Stdio::null()).stdout(Stdio::piped()).spawn()
}

pub struct Microphone {
    child: Arc<Mutex<Child>>,
    stopping: Arc<AtomicBool>,
}

impl Microphone {
    /// `program`: a recorder with the options of `pw-record`, in place of those of the system. `most`: samples of the longest
    /// recording.
    pub fn open(program: Option<&str>, id: u64, most: usize, events: Sender<Event>) -> Result<Microphone> {
        let mut child = match program {
            Some(program) => spawn(program, PIPEWIRE)?,
            None => match spawn("pw-record", PIPEWIRE) {
                Err(error) if error.kind() == ErrorKind::NotFound => spawn("parec", PULSE).map_err(|error| {
                    let hint = "no recorder found, install the package pipewire-bin";
                    if error.kind() == ErrorKind::NotFound { Error::other(hint) } else { error }
                })?,
                child => child?,
            },
        };
        let mut sound = child.stdout.take().ok_or_else(|| Error::other("no output"))?;
        let microphone = Microphone { child: Arc::new(Mutex::new(child)), stopping: Arc::default() };
        let (child, stopping) = (microphone.child.clone(), microphone.stopping.clone());
        std::thread::spawn(move || {
            let (mut heard, mut tail, mut error) = (0, TAIL, None);
            let mut bytes = [0; 2 * CHUNK];
            while tail > 0 && heard < most {
                if let Err(problem) = sound.read_exact(&mut bytes) {
                    // The end of the program after `cancel` is no problem, but nobody listens then.
                    error = Some(format!("the microphone stopped: {problem}"));
                    break;
                }
                heard += CHUNK;
                if stopping.load(Ordering::Relaxed) {
                    tail = tail.saturating_sub(CHUNK);
                }
                if events.send(Event::Sound { id, samples: bytes.to_vec() }).is_err() {
                    break;
                }
            }
            end(&child);
            let _ = events.send(Event::SoundEnd { id, error });
        });
        Ok(microphone)
    }

    /// Records the tail, then `Event::SoundEnd` comes.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        end(&self.child);
    }
}

fn end(child: &Mutex<Child>) {
    if let Ok(mut child) = child.lock() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Loudness for the display: 0 is quiet, 1 is loud speech.
pub fn level(samples: &[u8]) -> f32 {
    let samples = samples.as_chunks::<2>().0;
    let power: f32 = samples.iter().map(|&pair| (f32::from(i16::from_le_bytes(pair)) / 32768.).powi(2)).sum();
    let decibels = 10. * (power / samples.len().max(1) as f32).max(1e-10).log10();
    ((decibels + 55.) / 40.).clamp(0., 1.)
}
