# Sherpa Nemotron implementation plan

> For agentic workers: use subagent-driven-development for the independent worker, adapter, and packaging tasks, then review and integrate them.

**Goal:** Build the meeting app with Tauri and native sherpa-onnx Nemotron recognition/capture on Windows and macOS.

**Architecture:** Preserve the existing Node meeting journal and AI modules. Replace the Python subprocess with a native Rust worker and bundle the fixed 560 ms INT8 model.

**Tech Stack:** Tauri 2, Node 22+, Rust, sherpa-onnx 2.0.3, CPAL, sinc resampling.

**Spec:** `docs/tauri-sherpa.md`

## Global constraints

- Exact model: `nemotron-speech-streaming-en-0.6b`; four CPU threads by default.
- Preserve JSON-line worker protocol and existing six-second audio recovery semantics.
- Bundle native worker/model; ship no Python/PyTorch/FFmpeg; retain macOS BlackHole routing.
- Preserve session data, API credentials, unrelated changes and AI behavior.
- Build public artifacts; exclude private `.env` defaults. No release publication.

## Task 1: Native worker

**Files:** create `native/Cargo.toml`, `native/Cargo.lock`, and `native/src/{main,recognition,audio}.rs`.

**Interface:** consume load/capture/transcribe requests from the spec; produce validated transcript timing, audio meters/PCM, progress and errors. Native target name is `meeting-speech-worker`.

- [ ] Write Rust regression tests for bounded WAV parsing, token-to-word conversion/clamping, resampling/mixing, invalid gains, and final flush. Verify the missing implementation fails.
- [ ] Implement the exact protocol, serial inference actor, CPAL microphone/WASAPI/BlackHole capture, bounded channels, anti-alias resampling, responsive controls and final-frame-before-ack semantics.
- [ ] Run Rust tests and real CPU recognition with the selected model; measure load/inference and inspect timing.
- [ ] Self-review and report validation/limitations for independent review.

## Task 2: Adapter and application contract

**Files:** modify `lib/speech.cjs`, `lib/settings.cjs`, `main.cjs`, `renderer/app.js`, `renderer/index.html`, `test/{speech,settings,renderer,main,backend}.test.cjs`; replace the worker fixture with `test/fixtures/speech-worker.cjs`; remove `python/` and its obsolete tests once native checks exist.

**Interface:** launch source or bundled native worker via optional `{command,args}` worker spec; use `MEETING_SPEECH_WORKER` and `MEETING_MODEL_CACHE`. Keep `SpeechEngine` methods and recording callers intact.

- [ ] Write failing tests proving old settings migrate to Nemotron, native protocol roundtrips, timeout/cancel/retry and startup/stop safeguards remain valid.
- [ ] Replace interpreter/model/batch plumbing and stale labels, keep API keys and session data unchanged, and expose the fixed model/thread setting.
- [ ] Run the complete Node suite and Vite production build; report regression coverage for review.

## Task 3: Packaging

**Files:** modify `scripts/prepare-resources.cjs`, Windows portable prepare/build/verify scripts, `scripts/native-smoke.cjs`, `scripts/release-macos.cjs`, `scripts/PortableLauncher.cs`, `.github/workflows/`; create a checksum-pinned `scripts/prepare-speech.cjs`. Coordinate Tauri resource mappings and version updates with root.

**Interface:** prepare native release executable and fixed model at the spec paths; place worker under runtime/native and model under models; make Windows/macOS artifacts self-contained.

- [ ] Add a small self-check/regression for model metadata/hash validation and native artifact contents; observe failure before implementation.
- [ ] Download/verify the exact model archive, extract only known files, build the native worker, bundle Node/native assets, remove Python/FFmpeg install steps and update portable environment setup.
- [ ] Update CI to build/test native worker and real recognition on Windows/macOS. Do not modify credentials or publish releases.
- [ ] Run packaging tests/build validation and report for review.

## Integration and delivery

- [ ] Review each owned file set and fix concrete findings.
- [ ] Set version 0.5.0 and update Tauri resources, documentation/notices and verification record.
- [ ] Run the complete Node/Rust checks, native speech smoke, frontend/Tauri build, native Windows capture/UI and macOS CI.
- [ ] Verify artifact hashes/resources and deliver reviewable builds with hardware/signing limits clearly stated.
