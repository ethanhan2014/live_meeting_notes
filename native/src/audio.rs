use crate::Emitter;
use crossbeam_channel::{bounded, Receiver, Sender};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

const SAMPLE_RATE: usize = 16_000;
const PACKET_SAMPLES: usize = SAMPLE_RATE / 10;
const MAX_PENDING_SAMPLES: usize = SAMPLE_RATE * 5;
const INPUT_QUEUE: usize = 64;

#[derive(Clone, Copy, Debug)]
pub struct CaptureSettings {
    mic_gain: f32,
    system_gain: f32,
    muted: bool,
    paused: bool,
}

impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            mic_gain: 1.0,
            system_gain: 1.0,
            muted: false,
            paused: false,
        }
    }
}

impl CaptureSettings {
    fn update(&mut self, value: &Value) -> Result<(), String> {
        let object = value
            .as_object()
            .ok_or_else(|| "Invalid capture settings.".to_string())?;
        let mut next = *self;
        for (name, setting) in [
            ("micGain", &mut next.mic_gain),
            ("systemGain", &mut next.system_gain),
        ] {
            if let Some(value) = object.get(name) {
                *setting = value
                    .as_f64()
                    .filter(|value| value.is_finite() && (0.0..=3.0).contains(value))
                    .map(|value| value as f32)
                    .ok_or_else(|| format!("Invalid {name} value."))?;
            }
        }
        if let Some(value) = object.get("muted") {
            next.muted = value
                .as_bool()
                .ok_or_else(|| "Invalid muted value.".to_string())?;
        }
        if let Some(value) = object.get("paused") {
            next.paused = value
                .as_bool()
                .ok_or_else(|| "Invalid paused value.".to_string())?;
        }
        validate_gain(next.mic_gain)?;
        validate_gain(next.system_gain)?;
        *self = next;
        Ok(())
    }
}

fn validate_gain(value: f32) -> Result<(), String> {
    if !value.is_finite() || !(0.0..=3.0).contains(&value) {
        Err("Capture gain must be between 0 and 3.".into())
    } else {
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AudioFrame {
    pcm: Vec<f32>,
    mic: f32,
    system: f32,
    raw_mic: f32,
    raw_system: f32,
    mixed: f32,
    peak: f32,
}

fn mix_samples(
    mic: &[f32],
    system: &[f32],
    settings: &CaptureSettings,
) -> Result<AudioFrame, String> {
    validate_gain(settings.mic_gain)?;
    validate_gain(settings.system_gain)?;
    if mic.is_empty()
        || mic.len() != system.len()
        || mic.iter().chain(system).any(|value| !value.is_finite())
    {
        return Err("Audio sources returned invalid samples.".into());
    }
    let muted_mic = settings.muted || settings.paused;
    let muted_system = settings.paused;
    let mut pcm = Vec::with_capacity(mic.len());
    let mut mic_power = 0.0;
    let mut system_power = 0.0;
    let mut raw_mic_power = 0.0;
    let mut raw_system_power = 0.0;
    let mut mixed_power = 0.0;
    let mut peak = 0.0f32;
    for (raw_mic, raw_system) in mic.iter().zip(system) {
        let m = if muted_mic {
            0.0
        } else {
            raw_mic * settings.mic_gain
        };
        let s = if muted_system {
            0.0
        } else {
            raw_system * settings.system_gain
        };
        let mixed = m + s;
        if !m.is_finite() || !s.is_finite() || !mixed.is_finite() {
            return Err("Audio device returned invalid samples.".into());
        }
        pcm.push(mixed.clamp(-1.0, 1.0));
        mic_power += (m * m) as f64;
        system_power += (s * s) as f64;
        raw_mic_power += (raw_mic * raw_mic) as f64;
        raw_system_power += (raw_system * raw_system) as f64;
        mixed_power += (mixed * mixed) as f64;
        peak = peak.max(mixed.abs());
    }
    let rms = |power: f64| (power / mic.len() as f64).sqrt() as f32;
    Ok(AudioFrame {
        pcm,
        mic: rms(mic_power),
        system: rms(system_power),
        raw_mic: rms(raw_mic_power),
        raw_system: rms(raw_system_power),
        mixed: rms(mixed_power),
        peak,
    })
}

struct SincResampler {
    sample_rate: usize,
    input_chunk: usize,
    input: Vec<f32>,
    output: VecDeque<f32>,
    total_input: usize,
    generated: usize,
    inner: Option<SincFixedIn<f32>>,
}

impl SincResampler {
    fn new(sample_rate: u32) -> Result<Self, String> {
        let rate = sample_rate as usize;
        if !(8_000..=192_000).contains(&rate) {
            return Err("Unsupported audio sample rate.".into());
        }
        let input_chunk = (rate / 10).max(1);
        let inner = if rate == SAMPLE_RATE {
            None
        } else {
            Some(
                SincFixedIn::new(
                    SAMPLE_RATE as f64 / rate as f64,
                    1.0,
                    SincInterpolationParameters {
                        sinc_len: 128,
                        f_cutoff: 0.95,
                        oversampling_factor: 128,
                        interpolation: SincInterpolationType::Cubic,
                        window: WindowFunction::BlackmanHarris,
                    },
                    input_chunk,
                    1,
                )
                .map_err(|error| format!("Could not create audio resampler: {error}"))?,
            )
        };
        Ok(Self {
            sample_rate: rate,
            input_chunk,
            input: Vec::new(),
            output: VecDeque::new(),
            total_input: 0,
            generated: 0,
            inner,
        })
    }

    fn push(&mut self, input: &[f32]) -> Result<(), String> {
        if input.iter().any(|sample| !sample.is_finite()) {
            return Err("Audio device returned invalid samples.".into());
        }
        self.total_input = self.total_input.saturating_add(input.len());
        if self.inner.is_none() {
            self.output.extend(input.iter().copied());
            self.generated += input.len();
            return Ok(());
        }
        self.input.extend_from_slice(input);
        while self.input.len() >= self.input_chunk {
            let chunk = self.input.drain(..self.input_chunk).collect::<Vec<_>>();
            let result = self
                .inner
                .as_mut()
                .unwrap()
                .process(&[chunk], None)
                .map_err(|error| format!("Audio resampling failed: {error}"))?;
            self.generated += result[0].len();
            self.output.extend(result[0].iter().copied());
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        if self.inner.is_none() {
            return Ok(());
        }
        let expected = (self.total_input as f64 * SAMPLE_RATE as f64 / self.sample_rate as f64)
            .round() as usize;
        for _ in 0..4 {
            let needed = expected.saturating_sub(self.generated);
            if needed == 0 {
                break;
            }
            let wave = [&self.input[..]];
            let input = if self.input.is_empty() {
                None
            } else {
                Some(&wave[..])
            };
            let result = self
                .inner
                .as_mut()
                .unwrap()
                .process_partial(input, None)
                .map_err(|error| format!("Audio resampling failed: {error}"))?;
            let take = needed.min(result[0].len());
            self.output.extend(result[0].iter().take(take).copied());
            self.generated += take;
            self.input.clear();
            if take == 0 {
                break;
            }
        }
        if self.generated < expected {
            return Err("Audio resampler could not flush its final samples.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
fn resample_to_16khz(samples: &[f32], sample_rate: u32) -> Result<Vec<f32>, String> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }
    let mut resampler = SincResampler::new(sample_rate)?;
    resampler.push(samples)?;
    resampler.finish()?;
    Ok(resampler.output.into_iter().collect())
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Source {
    Mic,
    System,
}

enum InputEvent {
    Samples {
        source: Source,
        sample_rate: u32,
        mono: Vec<f32>,
    },
    Error(String),
}

struct SourceState {
    resampler: SincResampler,
    samples: VecDeque<f32>,
}

#[allow(dead_code)]
impl SourceState {
    fn new(rate: u32) -> Result<Self, String> {
        Ok(Self {
            resampler: SincResampler::new(rate)?,
            samples: VecDeque::new(),
        })
    }
    fn push(&mut self, input: &[f32]) -> Result<(), String> {
        self.resampler.push(input)?;
        self.samples.extend(self.resampler.output.drain(..));
        if self.samples.len() > MAX_PENDING_SAMPLES {
            return Err(
                "Audio capture queue overflowed. Stop and save the meeting, then retry.".into(),
            );
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<(), String> {
        self.resampler.finish()?;
        self.samples.extend(self.resampler.output.drain(..));
        Ok(())
    }
}

struct RunningCapture {
    mic_stream: Option<cpal::Stream>,
    system_stream: Option<cpal::Stream>,
    mic: SourceState,
    system: SourceState,
    #[cfg(target_os = "windows")]
    loopback: Option<Loopback>,
}

impl RunningCapture {
    fn stop_streams(&mut self) -> Result<(), String> {
        drop(self.mic_stream.take());
        drop(self.system_stream.take());
        #[cfg(target_os = "windows")]
        if let Some(mut loopback) = self.loopback.take() {
            loopback.stop()?;
        }
        Ok(())
    }
}

pub struct CaptureManager {
    tx: Sender<Command>,
}

enum Command {
    Devices(Sender<Result<Value, String>>),
    Start(Value, Sender<Result<Value, String>>),
    Stop(Sender<Result<Value, String>>),
    Settings(Value, Sender<Result<Value, String>>),
    Shutdown(Sender<Result<Value, String>>),
}

impl CaptureManager {
    pub fn new(emitter: Emitter) -> Self {
        let (tx, rx) = bounded(8);
        thread::Builder::new()
            .name("audio-capture".into())
            .spawn(move || capture_actor(rx, emitter))
            .expect("start audio capture actor");
        Self { tx }
    }

    pub fn devices(&self) -> Result<Value, String> {
        self.request(|reply| Command::Devices(reply), Duration::from_secs(10))
    }
    pub fn start(&self, value: Value) -> Result<Value, String> {
        self.request(
            |reply| Command::Start(value, reply),
            Duration::from_secs(20),
        )
    }
    pub fn stop(&self) -> Result<Value, String> {
        self.request(|reply| Command::Stop(reply), Duration::from_secs(10))
    }
    pub fn settings(&self, value: Value) -> Result<Value, String> {
        self.request(
            |reply| Command::Settings(value, reply),
            Duration::from_secs(3),
        )
    }
    pub fn shutdown(&self) -> Result<Value, String> {
        self.request(|reply| Command::Shutdown(reply), Duration::from_secs(5))
    }

    fn request(
        &self,
        build: impl FnOnce(Sender<Result<Value, String>>) -> Command,
        timeout: Duration,
    ) -> Result<Value, String> {
        let (reply, rx) = bounded(1);
        self.tx
            .send_timeout(build(reply), Duration::from_secs(1))
            .map_err(|_| "Audio capture control queue is unavailable.".to_string())?;
        rx.recv_timeout(timeout).map_err(|_| {
            "Audio capture control timed out; pending audio remains recoverable.".to_string()
        })?
    }
}

fn capture_actor(rx: Receiver<Command>, emitter: Emitter) {
    let (input_tx, input_rx) = bounded(INPUT_QUEUE);
    let overflow = Arc::new(AtomicBool::new(false));
    let mut capture: Option<RunningCapture> = None;
    let mut settings = CaptureSettings::default();
    loop {
        let mut failed = None;
        while let Ok(input) = input_rx.try_recv() {
            if let Some(current) = capture.as_mut() {
                if let Err(error) = process_input(input, current, &settings, &emitter) {
                    failed = Some(error);
                    break;
                }
            }
        }
        if overflow.swap(false, Ordering::AcqRel) {
            failed = Some(
                "Audio capture queue overflowed. Stop and save the meeting, then retry.".into(),
            );
        }
        if let Some(error) = failed {
            emitter.event("capture-error", json!(error));
            let _ = stop_capture(&mut capture, &input_rx, &settings, &emitter);
        }
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(Command::Devices(reply)) => {
                let _ = reply.send(list_devices());
            }
            Ok(Command::Start(value, reply)) => {
                if let Err(error) = stop_capture(&mut capture, &input_rx, &settings, &emitter) {
                    let _ = reply.send(Err(error));
                    continue;
                }
                let mut next_settings = CaptureSettings::default();
                let result = next_settings
                    .update(&value)
                    .and_then(|_| start_capture(&value, input_tx.clone(), overflow.clone()));
                match result {
                    Ok(next) => {
                        settings = next_settings;
                        capture = Some(next);
                        let _ = reply.send(Ok(Value::Null));
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                }
            }
            Ok(Command::Stop(reply)) => {
                let result =
                    stop_capture(&mut capture, &input_rx, &settings, &emitter).map(|_| Value::Null);
                let _ = reply.send(result);
            }
            Ok(Command::Settings(value, reply)) => {
                let result = settings.update(&value).map(|_| Value::Null);
                let _ = reply.send(result);
            }
            Ok(Command::Shutdown(reply)) => {
                let result =
                    stop_capture(&mut capture, &input_rx, &settings, &emitter).map(|_| Value::Null);
                let _ = reply.send(result);
                break;
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                let _ = stop_capture(&mut capture, &input_rx, &settings, &emitter);
                break;
            }
        }
    }
}

fn process_input(
    input: InputEvent,
    capture: &mut RunningCapture,
    settings: &CaptureSettings,
    emitter: &Emitter,
) -> Result<(), String> {
    match input {
        InputEvent::Error(error) => Err(error),
        InputEvent::Samples {
            source: Source::Mic,
            sample_rate,
            mono,
        } => {
            if capture.mic.resampler.sample_rate != sample_rate as usize {
                return Err("Microphone sample rate changed during capture.".into());
            }
            capture.mic.push(&mono)?;
            emit_ready(capture, settings, emitter)
        }
        InputEvent::Samples {
            source: Source::System,
            sample_rate,
            mono,
        } => {
            if capture.system.resampler.sample_rate != sample_rate as usize {
                return Err("System audio sample rate changed during capture.".into());
            }
            capture.system.push(&mono)?;
            emit_ready(capture, settings, emitter)
        }
    }
}

fn emit_ready(
    capture: &mut RunningCapture,
    settings: &CaptureSettings,
    emitter: &Emitter,
) -> Result<(), String> {
    while capture.mic.samples.len() >= PACKET_SAMPLES
        && capture.system.samples.len() >= PACKET_SAMPLES
    {
        emit_packet(capture, PACKET_SAMPLES, settings, emitter)?;
    }
    Ok(())
}

fn emit_packet(
    capture: &mut RunningCapture,
    count: usize,
    settings: &CaptureSettings,
    emitter: &Emitter,
) -> Result<(), String> {
    let mic = (0..count)
        .map(|_| capture.mic.samples.pop_front().unwrap_or(0.0))
        .collect::<Vec<_>>();
    let system = (0..count)
        .map(|_| capture.system.samples.pop_front().unwrap_or(0.0))
        .collect::<Vec<_>>();
    let frame = mix_samples(&mic, &system, settings)?;
    emitter.event(
        "audio",
        serde_json::to_value(frame).map_err(|error| error.to_string())?,
    );
    Ok(())
}

fn stop_capture(
    capture: &mut Option<RunningCapture>,
    input_rx: &Receiver<InputEvent>,
    settings: &CaptureSettings,
    emitter: &Emitter,
) -> Result<(), String> {
    let Some(mut current) = capture.take() else {
        while input_rx.try_recv().is_ok() {}
        return Ok(());
    };
    let mut result = current.stop_streams();
    while let Ok(input) = input_rx.try_recv() {
        if let Err(error) = process_input(input, &mut current, settings, emitter) {
            result = Err(error);
        }
    }
    if let Err(error) = current.mic.finish() {
        result = Err(error);
    }
    if let Err(error) = current.system.finish() {
        result = Err(error);
    }
    if let Err(error) = drain_pending_samples(
        &mut current.mic.samples,
        &mut current.system.samples,
        settings,
        |frame| {
            emitter.event(
                "audio",
                serde_json::to_value(frame).map_err(|error| error.to_string())?,
            );
            Ok(())
        },
    ) {
        result = Err(error);
    }
    result
}

fn drain_pending_samples(
    mic: &mut VecDeque<f32>,
    system: &mut VecDeque<f32>,
    settings: &CaptureSettings,
    mut emit: impl FnMut(AudioFrame) -> Result<(), String>,
) -> Result<(), String> {
    while !mic.is_empty() || !system.is_empty() {
        let count = mic.len().max(system.len()).min(PACKET_SAMPLES);
        let left = (0..count)
            .map(|_| mic.pop_front().unwrap_or(0.0))
            .collect::<Vec<_>>();
        let right = (0..count)
            .map(|_| system.pop_front().unwrap_or(0.0))
            .collect::<Vec<_>>();
        emit(mix_samples(&left, &right, settings)?)?;
    }
    Ok(())
}

#[derive(Serialize)]
struct DeviceInfo {
    id: String,
    name: String,
}

fn list_devices() -> Result<Value, String> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        let devices = host
            .input_devices()
            .map_err(|error| format!("Could not enumerate microphones: {error}"))?;
        let list = devices
            .enumerate()
            .filter_map(|(index, device)| {
                device.name().ok().map(|name| DeviceInfo {
                    id: format!("mic:{index}"),
                    name,
                })
            })
            .collect::<Vec<_>>();
        return serde_json::to_value(list).map_err(|error| error.to_string());
    }
    #[allow(unreachable_code)]
    Ok(json!([]))
}

fn start_capture(
    value: &Value,
    tx: Sender<InputEvent>,
    overflow: Arc<AtomicBool>,
) -> Result<RunningCapture, String> {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    {
        #[cfg(target_os = "macos")]
        use cpal::traits::DeviceTrait;
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        let microphones = host
            .input_devices()
            .map_err(|error| format!("Could not enumerate microphones: {error}"))?
            .enumerate()
            .collect::<Vec<_>>();
        let selected = value
            .get("microphone")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mic = if selected.is_empty() {
            host.default_input_device()
                .ok_or_else(|| "Select a microphone and check audio permissions.".to_string())?
        } else {
            let index = selected
                .strip_prefix("mic:")
                .and_then(|value| value.parse::<usize>().ok())
                .ok_or_else(|| {
                    "Selected microphone is no longer available; rescan devices.".to_string()
                })?;
            microphones
                .into_iter()
                .find_map(|(device_index, device)| (device_index == index).then_some(device))
                .ok_or_else(|| {
                    "Selected microphone is no longer available; rescan devices.".to_string()
                })?
        };
        #[cfg(target_os = "macos")]
        let mic_name = mic.name().unwrap_or_default();
        let (mic_stream, mic_rate) =
            make_input_stream(&mic, Source::Mic, tx.clone(), overflow.clone())?;
        #[cfg(target_os = "windows")]
        {
            let loopback = start_loopback(tx, overflow)?;
            return Ok(RunningCapture {
                mic_stream: Some(mic_stream),
                system_stream: None,
                mic: SourceState::new(mic_rate)?,
                system: SourceState::new(48_000)?,
                loopback: Some(loopback),
            });
        }
        #[cfg(target_os = "macos")]
        {
            let system = host.input_devices().map_err(|error| format!("Could not enumerate system audio devices: {error}"))?
                .find(|device| device.name().map(|name| name.to_lowercase().contains("blackhole")).unwrap_or(false))
                .ok_or_else(|| "Install BlackHole 2ch, route output through a Multi-Output Device, and allow microphone access in System Settings → Privacy & Security.".to_string())?;
            if system.name().unwrap_or_default() == mic_name {
                return Err(
                    "Select a physical microphone and check the system output device.".into(),
                );
            }
            let (system_stream, system_rate) =
                make_input_stream(&system, Source::System, tx, overflow)?;
            return Ok(RunningCapture {
                mic_stream: Some(mic_stream),
                system_stream: Some(system_stream),
                mic: SourceState::new(mic_rate)?,
                system: SourceState::new(system_rate)?,
            });
        }
        #[cfg(target_os = "linux")]
        {
            let _ = (mic_stream, mic_rate, tx, overflow);
            Err("Native dual-source capture is available on Windows and macOS.".into())
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("Native audio capture is unavailable on this platform.".into())
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
fn make_input_stream(
    device: &cpal::Device,
    source: Source,
    tx: Sender<InputEvent>,
    overflow: Arc<AtomicBool>,
) -> Result<(cpal::Stream, u32), String> {
    use cpal::traits::{DeviceTrait, StreamTrait};
    let supported = device
        .default_input_config()
        .map_err(|error| format!("Could not open audio device: {error}"))?;
    let rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let config = supported.config();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            build_input::<f32>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::F64 => {
            build_input::<f64>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::I8 => {
            build_input::<i8>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::I16 => {
            build_input::<i16>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::I32 => {
            build_input::<i32>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::I64 => {
            build_input::<i64>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::U8 => {
            build_input::<u8>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::U16 => {
            build_input::<u16>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::U32 => {
            build_input::<u32>(device, &config, channels, source, rate, tx, overflow)?
        }
        cpal::SampleFormat::U64 => {
            build_input::<u64>(device, &config, channels, source, rate, tx, overflow)?
        }
        format => return Err(format!("Unsupported audio format: {format:?}")),
    };
    stream
        .play()
        .map_err(|error| format!("Could not start audio device: {error}"))?;
    Ok((stream, rate))
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
fn build_input<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    source: Source,
    rate: u32,
    tx: Sender<InputEvent>,
    overflow: Arc<AtomicBool>,
) -> Result<cpal::Stream, String>
where
    T: cpal::Sample + cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    let errors = tx.clone();
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let mono = data
                    .chunks_exact(channels)
                    .map(|frame| {
                        frame
                            .iter()
                            .map(|sample| sample.to_sample::<f32>())
                            .sum::<f32>()
                            / channels as f32
                    })
                    .collect::<Vec<_>>();
                send_samples(&tx, &overflow, source, rate, mono);
            },
            move |error| {
                let _ = errors.try_send(InputEvent::Error(format!("Audio stream failed: {error}")));
            },
            None,
        )
        .map_err(|error| format!("Could not create audio stream: {error}"))
}

fn send_samples(
    tx: &Sender<InputEvent>,
    overflow: &AtomicBool,
    source: Source,
    sample_rate: u32,
    mut samples: Vec<f32>,
) {
    let chunk = (sample_rate as usize / 50).max(1);
    while !samples.is_empty() {
        let take = samples.len().min(chunk);
        let part = samples.drain(..take).collect::<Vec<_>>();
        if tx
            .try_send(InputEvent::Samples {
                source,
                sample_rate,
                mono: part,
            })
            .is_err()
        {
            overflow.store(true, Ordering::Release);
            return;
        }
    }
}

#[cfg(any(target_os = "windows", test))]
fn loopback_silence_frames(elapsed: Duration, sent_frames: usize) -> usize {
    ((elapsed.as_secs_f64() * 48_000.0).round() as usize).saturating_sub(sent_frames)
}

#[cfg(target_os = "windows")]
struct Loopback {
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
    done: Receiver<()>,
}

#[cfg(target_os = "windows")]
impl Loopback {
    fn stop(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.done
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| {
                "System audio loopback did not stop in time; pending audio remains recoverable."
                    .to_string()
            })?;
        if let Some(join) = self.join.take() {
            join.join()
                .map_err(|_| "System audio loopback thread failed to stop.".to_string())?;
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn start_loopback(tx: Sender<InputEvent>, overflow: Arc<AtomicBool>) -> Result<Loopback, String> {
    use std::sync::mpsc;
    use wasapi::{
        deinitialize, get_default_device, initialize_mta, Direction, SampleType, ShareMode,
        WaveFormat,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = stop.clone();
    let (ready, wait) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = bounded(1);
    let join = thread::Builder::new()
        .name("wasapi-loopback".into())
        .spawn(move || {
            if initialize_mta().ok().is_err() {
                let _ = ready.send(Err(
                    "Could not initialize Windows audio capture.".to_string()
                ));
                return;
            }
            let result = (|| -> Result<(), String> {
                let device = get_default_device(&Direction::Render)
                    .map_err(|error| format!("Could not open system audio loopback: {error}"))?;
                let mut client = device
                    .get_iaudioclient()
                    .map_err(|error| format!("Could not open system audio loopback: {error}"))?;
                let format = WaveFormat::new(32, 32, &SampleType::Float, 48_000, 2, None);
                client
                    .initialize_client(
                        &format,
                        1_000_000,
                        &Direction::Capture,
                        &ShareMode::Shared,
                        true,
                    )
                    .map_err(|error| {
                        format!("Could not initialize system audio loopback: {error}")
                    })?;
                let event = client
                    .set_get_eventhandle()
                    .map_err(|error| format!("Could not start system audio loopback: {error}"))?;
                let capture = client
                    .get_audiocaptureclient()
                    .map_err(|error| format!("Could not start system audio loopback: {error}"))?;
                client
                    .start_stream()
                    .map_err(|error| format!("Could not start system audio loopback: {error}"))?;
                let _ = ready.send(Ok(()));
                let started = std::time::Instant::now();
                let mut sent_frames = 0;
                while !thread_stop.load(Ordering::Acquire) {
                    let _ = event.wait_for_event(100);
                    if thread_stop.load(Ordering::Acquire) {
                        break;
                    }
                    let mut received_audio = false;
                    loop {
                        let frames = capture
                            .get_next_nbr_frames()
                            .map_err(|error| format!("System audio loopback failed: {error}"))?
                            .unwrap_or(0) as usize;
                        if frames == 0 {
                            break;
                        }
                        let mut bytes = vec![0; frames * 8];
                        let (count, flags) = capture
                            .read_from_device(&mut bytes)
                            .map_err(|error| format!("System audio loopback failed: {error}"))?;
                        let mono = if flags.silent {
                            vec![0.0; count as usize]
                        } else {
                            bytes[..count as usize * 8]
                                .chunks_exact(8)
                                .map(|frame| {
                                    let left = f32::from_le_bytes(frame[..4].try_into().unwrap());
                                    let right = f32::from_le_bytes(frame[4..].try_into().unwrap());
                                    (left + right) * 0.5
                                })
                                .collect()
                        };
                        sent_frames += count as usize;
                        received_audio |= count > 0;
                        send_samples(&tx, &overflow, Source::System, 48_000, mono);
                    }
                    if !received_audio {
                        // Silent output can signal empty events; use elapsed time so late wakes do not accumulate drift.
                        let silence = loopback_silence_frames(started.elapsed(), sent_frames);
                        sent_frames += silence;
                        send_samples(&tx, &overflow, Source::System, 48_000, vec![0.0; silence]);
                    }
                }
                let _ = client.stop_stream();
                Ok(())
            })();
            if let Err(error) = result {
                let _ = ready.try_send(Err(error.clone()));
                let _ = tx.try_send(InputEvent::Error(error));
            }
            deinitialize();
            let _ = done_tx.send(());
        })
        .map_err(|error| format!("Could not start system audio loopback: {error}"))?;
    match wait.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => Ok(Loopback {
            stop,
            join: Some(join),
            done: done_rx,
        }),
        Ok(Err(error)) => {
            stop.store(true, Ordering::Release);
            let _ = join.join();
            Err(error)
        }
        Err(_) => {
            stop.store(true, Ordering::Release);
            let _ = join.join();
            Err("System audio loopback did not open within 10 seconds.".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        drain_pending_samples, loopback_silence_frames, mix_samples, resample_to_16khz,
        CaptureSettings, SourceState,
    };
    use std::collections::VecDeque;
    use std::f32::consts::TAU;
    use std::time::Duration;

    #[test]
    fn silent_loopback_does_not_overflow_after_ten_minutes_of_late_wakeups() {
        let mut mic = SourceState::new(16_000).unwrap();
        let mut system = SourceState::new(16_000).unwrap();
        let mut sent_frames = 0;
        for tick in 1..=6_000 {
            mic.push(&[0.25; 1_616])
                .expect("Microphone queue overflowed during silent output");
            let silence = loopback_silence_frames(Duration::from_millis(tick * 101), sent_frames);
            sent_frames += silence;
            system.push(&vec![0.0; silence / 3]).unwrap();
            let paired = mic.samples.len().min(system.samples.len()) / 1_600 * 1_600;
            mic.samples.drain(..paired);
            system.samples.drain(..paired);
        }
        assert!(mic.samples.len() < 1_600 && system.samples.len() < 1_600);
    }

    #[test]
    fn silent_loopback_accounts_for_audio_already_received() {
        assert_eq!(
            loopback_silence_frames(Duration::from_millis(1_101), 48_000),
            4_848
        );
        assert_eq!(loopback_silence_frames(Duration::from_secs(1), 48_000), 0);
        assert_eq!(loopback_silence_frames(Duration::from_secs(1), 48_480), 0);
    }

    #[test]
    fn sinc_resampling_preserves_voice_band_and_rejects_aliases() {
        let tone = |frequency: f32| {
            (0..48_000)
                .map(|i| (TAU * frequency * i as f32 / 48_000.0).sin())
                .collect::<Vec<_>>()
        };
        let voice = resample_to_16khz(&tone(1_000.0), 48_000).unwrap();
        let alias = resample_to_16khz(&tone(18_000.0), 48_000).unwrap();
        assert_eq!(voice.len(), 16_000);
        let rms = |samples: &[f32]| {
            (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
        };
        assert!(rms(&voice[128..]) > 0.5);
        assert!(rms(&alias[128..]) < 0.03);
    }

    #[test]
    fn sinc_resampler_flushes_its_final_partial_input() {
        let mut input = vec![0.0; 4_800];
        input.push(0.8);
        let output = resample_to_16khz(&input, 48_000).unwrap();
        assert_eq!(output.len(), 1_600);
        assert!(output[output.len() - 1].abs() > 0.05);
    }

    #[test]
    fn controls_apply_before_pcm_and_reject_invalid_gain() {
        let settings = CaptureSettings {
            mic_gain: 2.0,
            system_gain: 0.5,
            muted: false,
            paused: false,
        };
        let mixed = mix_samples(&[0.2, -0.2], &[0.4, -0.4], &settings).unwrap();
        assert!((mixed.pcm[0] - 0.6).abs() < 1e-6);
        assert!((mixed.mic - 0.4).abs() < 1e-6);
        assert!((mixed.system - 0.2).abs() < 1e-6);
        assert!(mix_samples(
            &[1.0],
            &[0.0],
            &CaptureSettings {
                mic_gain: f32::NAN,
                ..settings
            }
        )
        .is_err());
        assert_eq!(
            mix_samples(
                &[0.5],
                &[0.25],
                &CaptureSettings {
                    muted: true,
                    ..settings
                }
            )
            .unwrap()
            .pcm,
            vec![0.125]
        );
        assert_eq!(
            mix_samples(
                &[0.5],
                &[0.25],
                &CaptureSettings {
                    paused: true,
                    ..settings
                }
            )
            .unwrap()
            .pcm,
            vec![0.0]
        );
    }

    #[test]
    fn capture_settings_update_transactionally() {
        let mut settings = CaptureSettings::default();
        settings
            .update(&serde_json::json!({"micGain": 1.5, "muted": true}))
            .unwrap();
        assert_eq!(settings.mic_gain, 1.5);
        assert!(settings.muted);
        assert!(settings
            .update(&serde_json::json!({"systemGain": -1}))
            .is_err());
        assert_eq!(settings.system_gain, 1.0);
        assert!(settings.muted);
    }

    #[test]
    fn stop_drain_emits_final_unpaired_samples_without_dropping_them() {
        let mut mic = VecDeque::from([0.4, 0.8]);
        let mut system = VecDeque::from([0.1]);
        let mut output = Vec::new();
        drain_pending_samples(
            &mut mic,
            &mut system,
            &CaptureSettings::default(),
            |frame| {
                output.push(frame.pcm);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(output, vec![vec![0.5, 0.8]]);
        assert!(mic.is_empty() && system.is_empty());
    }
}
