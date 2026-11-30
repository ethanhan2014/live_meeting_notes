# Live Meeting Notes

A Tauri 2 desktop app for local meeting transcription with [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) and [Nemotron Speech Streaming English 0.6B](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b), followed by AI summaries, action items and open questions after Stop.

Tauri hosts the interface and native dialogs. A bundled Node backend retains session history, corrections, action checkboxes, question research and automatic TXT/Markdown files. A native Rust worker captures microphone/system audio and runs the CPU INT8 model. The shipped app does not require Python, PyTorch or FFmpeg.

## Run from source

Install Node.js 22.12 or later, stable Rust and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). Windows needs Microsoft C++ Build Tools and WebView2; macOS needs Xcode Command Line Tools. Linux development additionally needs ALSA, GTK 3, WebKitGTK 4.1 and DBus development libraries.

```bash
npm ci
npm start
```

Resource preparation builds the native speech worker and verifies/downloads the selected model. The official 560 ms INT8 archive is about 464 MB, and extracted model files use about 632 MB. These are build-time downloads; packaged apps carry the model and recognize speech offline.

The fixed speech model is `nemotron-speech-streaming-en-0.6b`. Start with four CPU threads and adjust the existing thread setting after checking queue/inference metrics. Old Whisper model, batch and Python preferences migrate while retaining audio gains, API settings and transcript folders.

## Record a meeting

1. Select a physical microphone and use **Test audio** to check MIC and SYS. Configure system-audio routing below first.
2. Save your AI API/model choices. Gain preview and three-second silence calibration work during an audio test.
3. Click **Start meeting**. Model preparation reports its stage and supports cancellation. Audio devices must open before a session is created. The main window minimizes and a transcript panel opens.
4. Click **Stop**. Capture delivers its final samples, recognition drains, the transcript saves, the full window returns and AI notes generate. **Expand** restores the full window while recording continues.
5. Correct text, check actions, research questions, reopen history or export TXT/Markdown.

The existing audio journal writes chunks of up to six seconds with overlap. The native online recognizer consumes each saved WAV in 100 ms increments and flushes its tail; live saved text appears after each chunk completes. Token timing supports overlap trimming. The footer reports inference time, queue size, real-time factor and latency.

Capture includes all system sound. Teams mute does not mute this app; use **Mute mic** here. **Pause** silences both inputs while retaining elapsed time. Headphones reduce duplicate speaker audio entering the mic. Stop before changing devices.

## Audio routing

**Windows:** Native WASAPI loopback captures the default output along with the selected microphone. Enable microphone access for desktop apps in Windows Privacy settings. Silent system output must not block startup.

**macOS:** Install [BlackHole 2ch](https://github.com/ExistentialAudio/BlackHole). In Audio MIDI Setup, create a Multi-Output Device with BlackHole and your headphones/speakers. Use the physical output as clock source, enable BlackHole drift correction and select the Multi-Output Device as system output. Select a physical microphone in the app. Allow microphone access in System Settings → Privacy & Security; source launches may attribute access to Terminal.

Linux is supported for development and native file-recognition checks; a usable system-audio monitor/loopback device is required for capture.

## AI API configuration

Choose **Local proxy (OpenAI compatible)** or **Gemini API** in Settings. Configure the base URL, API key, summary model and optional answer model. A proxy base such as `http://127.0.0.1:4000/v1` uses `/chat/completions`. Gemini uses `https://generativelanguage.googleapis.com/v1beta`, a Gemini API key and a supported model. A blank answer model uses the summary model.

AI settings persist in `.env` in the app-data directory. The key is omitted from UI state, meeting documents and error messages. Leave the key input blank to keep it when the provider and URL are unchanged. Use **Test AI API connection** before generating notes. Public packages contain no API key.

Summary JSON is validated against the transcript. Owners, dates and evidence must come from cited passages. Gemini research uses Google Search grounding; generic proxy answers retain their existing unverified-source status. AI jobs can be cancelled and have a ten-minute timeout.

## Storage and privacy

Session JSON and app-data directories remain compatible: `%APPDATA%/Live Meeting Notes` on Windows, `~/Library/Application Support/Live Meeting Notes` on macOS and `~/.local/share/Live Meeting Notes` on Linux. Automatic TXT/Markdown files use the existing `scripts` folder or your configured transcript folder.

Each meeting saves its transcript, summary, tasks, questions, answers, sources and completion flags. Corrections, action checks and researched answers update those files. Externally edited TXT files are preserved, and transcript corrections invalidate derived notes/answers. Regeneration confirms before replacing reviewed results.

Audio is removed only after successful transcript/session saving. Pending WAV/timing journals survive interruption for recovery with the new native engine. Set `MEETING_DATA_DIR` to a temporary directory for isolated checks.

Speech stays local. AI summaries send transcript context to the selected provider; research sends the question and supporting passages. Native workers communicate over private stdio.

## Build and verify

```bash
npm test
cargo test --manifest-path native/Cargo.toml
npm run build:web
npm run prepare:resources
npm run build
```

Build on the matching OS/architecture. Tauri bundles Node, the native worker and the model. For a real recognition check, supply a short mono 16-kHz PCM WAV:

```bash
node scripts/native-smoke.cjs /absolute/path/short-english.wav
```

The Windows and macOS workflows run Node/native checks and real CPU speech recognition. See the [design](docs/tauri-sherpa.md) and [verification record](docs/verification.md).

## Windows portable executable

Double-click the portable EXE. It carries the native speech worker, Nemotron model, Node and fixed WebView2 runtime. First launch extracts them to a versioned cache under `%LOCALAPPDATA%/Live Meeting Notes/portable`; later launches reuse it. Settings and meeting files retain their existing app-data paths.

After building on Windows:

```powershell
./scripts/test-portable-windows.ps1
./scripts/prepare-portable-windows.ps1 -AppDirectory src-tauri/target/release -OutputDirectory resources/portable
./scripts/build-portable-windows.ps1 -PayloadDirectory resources/portable -Output dist/releases/Live-Meeting-Notes-0.5.0-windows-x64-portable.exe
./scripts/verify-portable-windows.ps1 -Executable dist/releases/Live-Meeting-Notes-0.5.0-windows-x64-portable.exe
```

Public packaging excludes `.env` and credential files. Windows builds are unsigned and enterprise policy may require approval. Fixed WebView2 updates require rebuilding the portable executable.

## macOS

The release pipeline targets Apple Silicon Macs. The native engine also supports Intel Mac builds from source. The app bundles its recognition runtime and model; BlackHole remains the system-audio routing prerequisite.

Run `npm run dist:mac` then `npm run release:mac` to produce DMG, ZIP and checksums under `dist/releases`. The release script verifies executable architecture, signatures, microphone declarations, model assets and backend startup. Builds use ad-hoc signatures and are not notarized.

## License

The app is [MIT licensed](LICENSE). The model uses the NVIDIA Open Model License; runtime/model notices are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
