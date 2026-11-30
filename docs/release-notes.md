# Live Meeting Notes 0.5.0

Tauri desktop meeting transcription with a native Rust sherpa-onnx worker and the CPU INT8 `nemotron-speech-streaming-en-0.6b` model. Python, PyTorch, WhisperX and the separate alignment model have been removed from the shipped runtime.

Microphone/system-audio capture, pause/mute, calibration, recoverable WAV journals, saved history, corrections and automatic TXT/Markdown documents remain available. AI summaries, tasks and question answers still use the configured proxy or Gemini API after Stop. Existing settings and meeting files retain their app-data locations.

## Windows

The portable EXE bundles the native worker, model, Node and fixed WebView2. First launch extracts a versioned runtime cache; recognition then runs locally. Public builds omit API credentials. Windows builds are unsigned; enterprise policy may require approval.

## macOS

Apple Silicon DMG/ZIP builds bundle the worker and model. System audio requires BlackHole 2ch and a Multi-Output Device. Allow microphone access in Privacy & Security. Builds use ad-hoc signatures and are not notarized.

The current six-second audio journal controls live saved-text updates. The online recognizer streams within each durable chunk; continuous sub-second provisional UI updates are outside this version. See [verification](verification.md) for measured checks and hardware limits.
