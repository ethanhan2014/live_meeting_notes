mod audio;
mod recognition;

use audio::CaptureManager;
use recognition::{start_actor, Job};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, BufWriter, Write},
    process,
    sync::{Arc, Mutex},
};

#[derive(Clone)]
pub struct Emitter(Arc<Mutex<BufWriter<io::Stdout>>>);

impl Emitter {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(BufWriter::new(io::stdout()))))
    }

    fn emit(&self, value: Value) {
        let mut output = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if serde_json::to_writer(&mut *output, &value).is_err()
            || output.write_all(b"\n").is_err()
            || output.flush().is_err()
        {
            eprintln!("Speech worker could not write to its JSON-line pipe.");
        }
    }

    fn event(&self, event: &str, value: Value) {
        self.emit(json!({"event": event, "value": value}));
    }

    fn reply(&self, id: Value, result: Result<Value, String>) {
        match result {
            Ok(value) => self.emit(json!({"id": id, "value": value})),
            Err(error) => self.emit(json!({"id": id, "error": error})),
        }
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Speech worker stopped: {error}");
        process::exit(1);
    }
}

fn run() -> io::Result<()> {
    let emitter = Emitter::new();
    let inference = start_actor(emitter.clone());
    let capture = CaptureManager::new(emitter.clone());
    let mut input = BufReader::new(io::stdin());
    while let Some(line) = read_bounded_line(&mut input, 65_536)? {
        if line.is_empty() {
            continue;
        }
        let request = match serde_json::from_slice::<Value>(&line) {
            Ok(value) => value,
            Err(error) => {
                emitter.reply(Value::Null, Err(format!("Invalid worker request: {error}")));
                continue;
            }
        };
        let object = match request.as_object() {
            Some(object) => object,
            None => {
                emitter.reply(Value::Null, Err("Worker request must be an object.".into()));
                continue;
            }
        };
        let id = object.get("id").cloned().unwrap_or(Value::Null);
        let value = object.get("value").cloned().unwrap_or(Value::Null);
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            emitter.reply(id, Err("Worker method must be a string.".into()));
            continue;
        };
        match method {
            "load" => submit(&inference, Job::Load { id, value }, &emitter),
            "transcribe" => submit(&inference, Job::Transcribe { id, value }, &emitter),
            "devices" => emitter.reply(id, capture.devices()),
            "capture-start" => emitter.reply(id, capture.start(value)),
            "capture-stop" => emitter.reply(id, capture.stop()),
            "capture-settings" => emitter.reply(id, capture.settings(value)),
            _ => emitter.reply(id, Err("Unknown worker method.".into())),
        }
    }
    let _ = capture.shutdown();
    let _ = inference.try_send(Job::Stop);
    Ok(())
}

fn submit(sender: &crossbeam_channel::Sender<Job>, job: Job, emitter: &Emitter) {
    let id = match &job {
        Job::Load { id, .. } | Job::Transcribe { id, .. } => id.clone(),
        Job::Stop => Value::Null,
    };
    if let Err(error) = sender.try_send(job) {
        let message = match error {
            crossbeam_channel::TrySendError::Full(_) => "Speech queue is full.",
            crossbeam_channel::TrySendError::Disconnected(_) => "Speech worker has stopped.",
        };
        emitter.reply(id, Err(message.into()));
    }
}

fn read_bounded_line(reader: &mut impl BufRead, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::with_capacity(limit.min(4096));
    let mut any = false;
    let mut too_long = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if any {
                if too_long {
                    Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Worker request too large.",
                    ))
                } else {
                    Ok(Some(line))
                }
            } else {
                Ok(None)
            };
        }
        any = true;
        let newline = available.iter().position(|byte| *byte == b'\n');
        let consumed = newline.map(|index| index + 1).unwrap_or(available.len());
        if !too_long {
            let room = limit.saturating_sub(line.len()).saturating_add(1);
            line.extend_from_slice(&available[..consumed.min(room)]);
            too_long = line.len() > limit;
        }
        reader.consume(consumed);
        if newline.is_some() {
            return if too_long {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Worker request too large.",
                ))
            } else {
                Ok(Some(line))
            };
        }
    }
}
