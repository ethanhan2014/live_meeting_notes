# macOS 0.5.0

The Tauri app bundles the native sherpa-onnx speech worker, CPU INT8 Nemotron English model and Node meeting/AI backend. There is no separate Python or ML environment to install.

Use the DMG or ZIP on an Apple Silicon Mac. Existing API settings, transcripts and session history retain their app-data paths. Enter your proxy/Gemini API details in the app; public packages contain no API key.

System audio requires [BlackHole 2ch](https://github.com/ExistentialAudio/BlackHole) and a Multi-Output Device. Select a physical microphone in the app and allow microphone access in macOS Privacy & Security. See the [README](../readme.md) for routing.

The app uses ad-hoc signing and is not notarized. Native hardware capture and sustained meeting performance require checks on the target machine.
