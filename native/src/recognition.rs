use crate::Emitter;
use crossbeam_channel::{bounded, Receiver, Sender};
use serde::Serialize;
use serde_json::{json, Value};
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig};
use std::{fs::File, path::Path, thread};

const MODEL_NAME: &str = "nemotron-speech-streaming-en-0.6b";
const SAMPLE_RATE: usize = 16_000;
const CHUNK_SAMPLES: usize = SAMPLE_RATE / 10;
const MAX_SAMPLES: usize = SAMPLE_RATE * 6;

#[derive(Serialize)]
struct Word {
    start: f64,
    end: f64,
    word: String,
}

pub enum Job {
    Load { id: Value, value: Value },
    Transcribe { id: Value, value: Value },
    Stop,
}

pub fn start_actor(emitter: Emitter) -> Sender<Job> {
    let (tx, rx) = bounded(2);
    thread::Builder::new()
        .name("speech-inference".into())
        .spawn(move || inference_actor(rx, emitter))
        .expect("start inference actor");
    tx
}

fn inference_actor(rx: Receiver<Job>, emitter: Emitter) {
    let mut recognizer = None;
    while let Ok(job) = rx.recv() {
        match job {
            Job::Stop => break,
            Job::Load { id, value } => {
                emitter.event("progress", json!("Loading Nemotron speech model…"));
                let result = load(&value, &emitter).map(|model| {
                    recognizer = Some(model);
                    json!({"ready": true})
                });
                emitter.reply(id, result);
            }
            Job::Transcribe { id, value } => {
                let result = recognizer
                    .as_ref()
                    .ok_or_else(|| "Load the Nemotron model before transcribing.".to_string())
                    .and_then(|model| transcribe(model, &value));
                emitter.reply(id, result);
            }
        }
    }
}

fn load(value: &Value, emitter: &Emitter) -> Result<OnlineRecognizer, String> {
    let settings: LoadSettings =
        serde_json::from_value(value.clone()).map_err(|_| "Invalid model settings.".to_string())?;
    if settings.speech_model != MODEL_NAME || settings.threads == 0 {
        return Err("Invalid Nemotron model settings.".into());
    }
    let cache = Path::new(&settings.cache);
    for filename in [
        "encoder.int8.onnx",
        "decoder.int8.onnx",
        "joiner.int8.onnx",
        "tokens.txt",
    ] {
        let path = cache.join(filename);
        if !path.is_file() || path.metadata().map(|meta| meta.len() == 0).unwrap_or(true) {
            return Err(format!("Missing Nemotron model file: {}", path.display()));
        }
    }
    let threads = settings.threads.min(
        thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1),
    );
    emitter.event("progress", json!("Initializing Nemotron CPU inference…"));
    let mut config = OnlineRecognizerConfig::default();
    config.model_config.transducer.encoder = Some(
        cache
            .join("encoder.int8.onnx")
            .to_string_lossy()
            .into_owned(),
    );
    config.model_config.transducer.decoder = Some(
        cache
            .join("decoder.int8.onnx")
            .to_string_lossy()
            .into_owned(),
    );
    config.model_config.transducer.joiner = Some(
        cache
            .join("joiner.int8.onnx")
            .to_string_lossy()
            .into_owned(),
    );
    config.model_config.tokens = Some(cache.join("tokens.txt").to_string_lossy().into_owned());
    config.model_config.num_threads = i32::try_from(threads).unwrap_or(i32::MAX);
    config.model_config.provider = Some("cpu".into());
    config.decoding_method = Some("greedy_search".into());
    OnlineRecognizer::create(&config)
        .ok_or_else(|| "sherpa-onnx could not load the Nemotron model.".into())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoadSettings {
    threads: usize,
    speech_model: String,
    cache: String,
}

fn transcribe(recognizer: &OnlineRecognizer, value: &Value) -> Result<Value, String> {
    let filename = value
        .as_str()
        .ok_or_else(|| "Expected a WAV filename.".to_string())?;
    let samples = read_pcm_wav(Path::new(filename))?;
    let duration = samples.len() as f64 / SAMPLE_RATE as f64;
    let stream = recognizer.create_stream();
    feed_pcm(
        &samples,
        |chunk| stream.accept_waveform(SAMPLE_RATE as i32, chunk),
        || stream.input_finished(),
    );
    let mut steps = 0;
    while recognizer.is_ready(&stream) {
        if steps == 4096 {
            return Err("Speech decoder did not drain.".into());
        }
        recognizer.decode(&stream);
        steps += 1;
    }
    let result = recognizer
        .get_result(&stream)
        .ok_or_else(|| "sherpa-onnx returned an invalid transcript.".to_string())?;
    if result.text.trim().is_empty() {
        return Ok(json!([]));
    }
    let timestamps = result.timestamps.unwrap_or_default();
    let words = words_from_tokens(&result.tokens, &timestamps, duration)?;
    let start = words.first().map(|word| word.start).unwrap_or(0.0);
    let end = words
        .last()
        .map(|word| word.end)
        .unwrap_or(duration)
        .max(start);
    Ok(json!([{ "start": start, "end": end, "text": result.text.trim(), "words": words }]))
}

fn read_pcm_wav(path: &Path) -> Result<Vec<f32>, String> {
    let file = File::open(path).map_err(|error| format!("Could not open WAV file: {error}"))?;
    let mut reader =
        hound::WavReader::new(file).map_err(|error| format!("Invalid PCM WAV file: {error}"))?;
    let spec = reader.spec();
    let frames = reader.duration() as usize;
    if spec.channels != 1
        || spec.sample_rate != SAMPLE_RATE as u32
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
        || frames == 0
        || frames > MAX_SAMPLES
    {
        return Err("Expected a mono 16-kHz PCM chunk of at most six seconds.".into());
    }
    reader
        .samples::<i16>()
        .map(|sample| {
            sample
                .map(|value| value as f32 / 32768.0)
                .map_err(|error| format!("Invalid PCM WAV data: {error}"))
        })
        .collect()
}

fn feed_pcm(mut samples: &[f32], mut accept: impl FnMut(&[f32]), input_finished: impl FnOnce()) {
    while !samples.is_empty() {
        let take = samples.len().min(CHUNK_SAMPLES);
        if take == CHUNK_SAMPLES {
            accept(&samples[..take]);
        } else {
            let mut padded = [0.0; CHUNK_SAMPLES];
            padded[..take].copy_from_slice(&samples[..take]);
            accept(&padded);
        }
        samples = &samples[take..];
    }
    let silence = [0.0; CHUNK_SAMPLES];
    for _ in 0..3 {
        accept(&silence);
    }
    input_finished();
}

fn words_from_tokens(
    tokens: &[String],
    timestamps: &[f32],
    duration: f64,
) -> Result<Vec<Word>, String> {
    if !duration.is_finite() || duration <= 0.0 || timestamps.iter().any(|time| !time.is_finite()) {
        return Err("sherpa-onnx returned invalid word timing.".into());
    }
    let mut words: Vec<Word> = Vec::new();
    let count = tokens.len().min(timestamps.len());
    for index in 0..count {
        let token = tokens[index].as_str();
        let normalized = token.trim();
        if normalized.is_empty() || matches!(normalized, "<blk>" | "<s>" | "</s>") {
            continue;
        }
        let starts_word = token.starts_with('▁') || token.starts_with(' ');
        let text = normalized.trim_start_matches('▁').trim_start().to_string();
        if text.is_empty() {
            continue;
        }
        let left = (timestamps[index] as f64).clamp(0.0, duration);
        let right = timestamps
            .get(index + 1)
            .map(|time| (*time as f64).clamp(0.0, duration))
            .unwrap_or(duration)
            .min(left + 0.5)
            .max(left);
        if starts_word || words.is_empty() {
            words.push(Word {
                start: left,
                end: right,
                word: format!(" {text}"),
            });
        } else {
            let word = words.last_mut().unwrap();
            word.word.push_str(&text);
            word.start = word.start.min(left);
            word.end = word.end.max(right);
        }
    }
    for word in &mut words {
        word.end = word.end.clamp(word.start, duration);
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::{feed_pcm, read_pcm_wav, words_from_tokens};
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "meeting-speech-worker-{}-{}-{name}.wav",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn accepts_only_bounded_mono_16khz_pcm_wav() {
        let path = temp_file("valid");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for sample in [i16::MIN, 0, i16::MAX] {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        assert_eq!(
            read_pcm_wav(&path).unwrap(),
            vec![-1.0, 0.0, i16::MAX as f32 / 32768.0]
        );
        fs::remove_file(path).unwrap();

        let path = temp_file("too-long");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..96_001 {
            writer.write_sample(0i16).unwrap();
        }
        writer.finalize().unwrap();
        assert!(read_pcm_wav(&path).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn token_timing_builds_words_and_clamps_to_source_duration() {
        let tokens = vec!["▁hel".into(), "lo".into(), " meeting".into(), ".".into()];
        let words = words_from_tokens(&tokens, &[5.8, 5.91, 6.2, 6.35], 6.0).unwrap();
        assert_eq!(
            words
                .iter()
                .map(|word| word.word.as_str())
                .collect::<Vec<_>>(),
            vec![" hello", " meeting."]
        );
        assert!((words[0].start - 5.8).abs() < 0.000_001);
        assert_eq!(words[0].end, 6.0);
        assert_eq!((words[1].start, words[1].end), (6.0, 6.0));
    }

    #[test]
    fn token_timing_does_not_extend_a_word_across_a_long_pause() {
        let tokens = vec![" one".into(), " two".into()];
        let words = words_from_tokens(&tokens, &[0.1, 2.0], 3.0).unwrap();
        assert!((words[0].end - 0.6).abs() < 0.000_001);
        assert_eq!(words[1].end, 2.5);
    }

    #[test]
    fn streaming_input_uses_hundred_ms_chunks_then_three_hundred_ms_flush() {
        let samples = vec![0.25; 2_000];
        let mut chunks = Vec::new();
        let mut finished = false;
        feed_pcm(
            &samples,
            |chunk| chunks.push(chunk.to_vec()),
            || finished = true,
        );
        assert_eq!(chunks.len(), 5);
        assert_eq!(
            chunks.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![1_600; 5]
        );
        assert_eq!(chunks[0], vec![0.25; 1_600]);
        assert_eq!(chunks[1], [vec![0.25; 400], vec![0.0; 1_200]].concat());
        assert!(chunks[2..]
            .iter()
            .all(|chunk| chunk.iter().all(|sample| *sample == 0.0)));
        assert!(finished);
    }
}
