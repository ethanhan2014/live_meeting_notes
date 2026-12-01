# Verification record

## Windows silent-output capture timing (0.5.1)

- Reproduced the exact capture queue overflow with a deterministic ten-minute simulation: 100 ms silence packets against 101 ms microphone intervals accumulate more than five seconds of unpaired microphone samples. Transcription runs on a separate actor; the affected local session metrics showed processing was keeping up.
- Silence generation now fills elapsed time minus all loopback frames already sent, on both timeouts and signaled events with no packets. Two regression tests cover late wakeups and avoiding duplicate silence when captured audio already covers the interval. Both failed with the old fixed 100 ms behavior and passed with the correction.
- All 105 Node tests, all 11 native Rust tests, the frontend build and Windows-target worker compilation passed locally.
- An automated local capture probe was blocked before startup by Defender Exploit Guard event 1121 (2026-12-01 14:29:43 UTC), managed rule `01443614-CD74-433A-B99E-2ECDC07BFC25`. The probe set both gains to zero and would create no meeting files or AI calls; physical capture results are unavailable. No security policy was changed.
- macOS Apple Silicon [CI run 46667778467](https://github.com/ethanhan2014/live_meeting_notes/actions/runs/46667778467) passed all 105 Node tests and 11 Rust tests, recognized the public six-second speech sample in 3,140 ms with word timing, and verified the 0.5.1 ARM64 DMG/ZIP.
- Windows x64 [CI run 46667778444](https://github.com/ethanhan2014/live_meeting_notes/actions/runs/46667778444) passed 104 Node tests with one platform-specific skip and all 11 Rust tests. Portable extraction/resource verification, packaged CPU recognition (2,842 ms for the same six-second public sample) and live backend state through the Tauri GUI passed for commit `97d111f9343bac6e1c2297ff7dc2061862006aea`.
- Delivered `Live-Meeting-Notes-0.5.1-windows-x64-portable.exe` and its `.sha256` file to `C:/Users/I849851/Downloads/`, preserving 0.5.0 and earlier downloads. Size: 949,009,920 bytes (about 906 MiB). The downloaded source artifact matched SHA256 `33460cb824532e0fc33358ab1ef28b1b6bc5529498a1e3cae940c38b33d3747d`; the copied file size matched. No tag or release was published.
- Local first-launch extraction of the new Downloads EXE was blocked by the same managed Defender rule (event 1121, 2026-12-01 14:48:09 UTC). This is separate from the capture timing bug. Windows policy authorization is needed before physical-device validation can proceed; long real meetings remain unverified.

## Native sherpa-onnx / Nemotron rebuild (0.5.0)

Implementation checks on 2026-11-30:

- 105 Node tests and nine Rust worker tests passed locally. Coverage includes settings migration, worker IPC/cancel/timeout/retry, recoverable session saving, bounded WAV parsing, BPE word reconstruction, sinc anti-alias filtering, mute/pause/gain validation and final capture-buffer flushing. The model-download file-stream regression covers archive finalization without a stalled file handle.
- The Vite frontend built and Windows-target Tauri compilation checks passed. Native worker Windows-target type checks passed separately.
- The official 560 ms INT8 Nemotron archive matched SHA256 `78e2b79fcf7271553a74402a76b771b09ea40117a39566a79f52235b23db6358`. Extracted encoder/decoder/joiner/tokens use about 632 MB.
- A native CPU check loaded the model in 2.27 seconds with a warm filesystem cache and recognized a 5.5-second public speech sample in 1.9 seconds with word timing. A separate six-second Node/worker integration check took 3.37 seconds. These are short file checks, not sustained meeting benchmarks.
- Windows x64 [CI run 46357223988](https://github.com/ethanhan2014/live_meeting_notes/actions/runs/46357223988) and macOS Apple Silicon [CI run 46357224077](https://github.com/ethanhan2014/live_meeting_notes/actions/runs/46357224077) completed successfully for commit `667e52aefa4135e8dae6827ed290498b9e00a713`. Windows passed 104 Node tests with one platform-specific skip; macOS passed all 105. Both passed all nine native Rust tests.
- Windows CI built the self-contained portable EXE, extracted and verified its resources, recognized the six-second public speech sample in 2,993 ms with word timing, and rendered live backend state through the packaged Tauri GUI. macOS built and verified the ARM64 DMG/ZIP and recognized the same sample in 3,783 ms with word timing. These are short file checks, not physical audio capture or sustained meeting benchmarks.
- Delivered `Live-Meeting-Notes-0.5.0-windows-x64-portable.exe` and its `.sha256` file to `C:/Users/I849851/Downloads/`, preserving earlier downloads. Size: 949,009,408 bytes (about 906 MiB). The downloaded source artifact matched SHA256 `1b845b6ad99655a5d7268ae1ce9adafaa7038daa88bb8f212bb180ae5d5c2864` before delivery. No tag or release was published.
- Local first-launch extraction and checksum reading of the Downloads copy were denied by Microsoft Defender Exploit Guard. Event 1121 identified managed rule `01443614-CD74-433A-B99E-2ECDC07BFC25` and this exact EXE path at 2026-11-30 05:26:13 UTC (launch) and 05:29:37 UTC (hash read). Windows security policy was not changed. Local capture/start/stop verification could not run; the file needs authorization under the managed policy before those checks can proceed.

Physical Windows/macOS capture, long meetings, headset/Bluetooth operation, device hot-plug, suspend and customer-accent accuracy remain unverified. Windows binaries are unsigned; Mac bundles use ad-hoc signing and are not notarized. The model is bundled, but captions retain the six-second durable journal cadence; 560 ms describes the model export, not end-to-end UI latency.

## Recording preparation (2026-11-29)

- The existing Windows standalone loaded its default models in 43–70 seconds on the local machine. Both offline and online cache lookup completed; microphone/loopback capture opened in about one second afterward. These were short capture checks, not meeting benchmarks.
- Preparation now displays speech-library, model, alignment, and audio-device stages and supports cancellation. Worker deadlines report a timeout instead of hiding it behind a closed-model error.
- 97 Node tests and six Python tests passed, including progress, preparation cancellation during loading and final persistence, and timeout/retry regressions. The frontend and Windows executable built successfully.
- The rebuilt Windows GUI displayed the loading stage and cancelled/retried twice with an isolated profile and no saved meeting data. Windows initially blocked the test executable under its enterprise ASR policy; the same file passed after Windows recorded user approval.
- Sustained recording and live AI summaries were not repeated for this change.

## Tauri / WhisperX rebuild (0.4.0)

Checked on 2026-11-27 in Linux/WSL. This section supersedes the Electron runtime/engine checks below for the current source.

Apple Silicon release verified in GitHub Actions run 46035218197: 91 Node tests and five Python tests passed; real CPU WhisperX recognition returned word timing in 2,669 ms for the 5.5-second public sample. The app and bundled Node were verified as ARM64, ad-hoc signatures and microphone declarations passed, and the packaged backend returned state with an isolated profile. DMG and ZIP hashes were verified after download. The companion Windows job exposed a CRLF test-import issue; that test fix passed separately on Windows.

- 90 Node tests passed, including meeting persistence, HTTP API adapters, dotenv reuse/default seeding, Markdown saving, startup capture failures, and quiet-period worker death.
- Five Python worker tests passed, including CPU/int8 loading, alignment, and capture-thread COM cleanup.
- Vite production builds produced both windows. Runtime preparation copied Windows Node, the backend, worker sources, schemas, and the Node runtime license.
- Rust compilation, including test targets, passed with native development packages extracted into a temporary Linux sysroot. This did not install packages into the host OS.
- The Windows x64 release compiled, and Tauri's Windows packager produced an NSIS installer. Packaged source files and Windows PE architectures were verified after extraction.
- The Windows app launched with an isolated profile and rendered live backend state. The Node entry uses a relative path because Windows verbatim entry paths caused Node to exit before controls connected.
- The supplied local proxy successfully generated validated synthetic notes using gpt-6-luna. Private API defaults are bundled in .env for first-launch seeding; keys are absent from Git-visible source and webview state. Live Gemini calls remain unverified.
- The Rust navigation test passed, accepting the app's local origins and rejecting external pages.
- A real WhisperX 3.8.6 CPU/int8 inference recognized a 5.5-second public JFK speech excerpt and returned word timings in 2,118 ms with the final dependency set. NumPy 2.2.6 also passed SoundCard's WASAPI binary-array compatibility check; newer NumPy removes that API. These are short checks, not a sustained meeting benchmark.

Actual WASAPI microphone/loopback capture, macOS BlackHole routing, device hot-plug, suspend, the installer UI, signing, and long meetings still need native verification. Python/WhisperX remains a separate prerequisite; previous portable Electron releases do not represent this rebuild. The private installer contains the configured API key and should not be published.

---

## Version 0.3.0

Checked on 2026-11-04. Native builds use commit `bfbafbca65b1d65cfd3416da8bfe31811442973e`; the later documentation update does not change packaged application files. All three jobs passed in [desktop build run 41916581472](https://github.com/ethanhan2014/live_meeting_notes/actions/runs/41916581472).

| Platform | Passed tests | Skipped tests |
| --- | ---: | ---: |
| Linux development environment | 96 | 0 |
| Windows x64 | 91 | 5 |
| macOS Apple Silicon | 96 | 0 |
| macOS Intel x64 | 96 | 0 |

Windows skips cover POSIX executable discovery, process-group cancellation and symlink-replacement behavior. The suite additionally covers Mac CLI paths, Finder installation discovery, cancellation during configuration preparation, writable transcript storage outside the app bundle, denied/ended system audio, and CPU worker limits.

- Both Mac architectures recognized a generated English sentence with finite segment and word timing. A single inference took 3,183 ms on the Apple Silicon runner and 898 ms on the Intel runner. These short checks are not sustained meeting benchmarks.
- Both Mac DMG/ZIP builds passed ad-hoc signature verification, microphone/system audio privacy declarations, Mach-O architecture checks, bundled application byte comparisons, external schema comparisons, and speech resource hashes.
- Each packaged Mac app launched with an isolated profile, loaded the bundled English speech backend, and shut down successfully. This startup check did not exercise microphone/system audio hardware capture or authenticated AI generation.
- The Windows portable EXE built successfully and passed application/schema/resource verification. Its packaged GUI was not launched in this CI run.
- A four-core Linux check of the actual speech server reproduced scheduling slowdown with six workers: approximately 14.3 seconds versus 2.3 seconds with four workers on the same 5.5-second public speech sample. The app now limits workers to available cores; lower user limits are retained. Benchmark output reports the actual count.
- The benchmark self-check and Git whitespace checks passed. Gitleaks found no secrets in source or Git history.

Mac builds are ad-hoc signed and not notarized; Gatekeeper or managed policy may block them. Windows builds remain unsigned. Real Teams capture, headsets/Bluetooth, device hot-plug, multi-monitor recording, suspend, sustained meetings and authenticated Mac AI calls remain manual checks. No credentials, global AI CLI configuration or meeting data were changed.

---

The following historical record describes development checks performed before version 0.2.0 publication, checked on 2026-11-04. Meeting fixtures were synthetic; audio benchmarks used a short public speech sample or generated noise.

## Automated tests

- Linux: **86 passed**, no failures or skips.
- Windows: **85 passed**, no failures; one test requiring Unix symlink-replacement semantics was skipped.
- Covered audio chunking, overlap, final-buffer flushing, bounded shutdown, recovery without duplicate replay, atomic session and export writes, concurrent save ordering, agent and citation validation, model/effort arguments, action completion, TXT imports, and preservation of externally edited TXT files.
- The shutdown regression retains committed words and chunk IDs when a delayed save overlaps audio cleanup.

## Native Windows UI

An isolated profile and generated speech streamed into Web Audio were used without capturing a real microphone or playing speech through PC speakers.

- Agent/model/effort controls persisted independent summary and answer choices.
- Action checkboxes persisted and survived TXT reopening with existing notes and answers.
- Automatic TXT documents saved successfully. External plain TXT imported into a new session; unsafe filenames were rejected.
- Starting recording minimized the main window and opened the live transcript panel at the current monitor's right edge.
- Recognition continued while the main window was minimized. The panel's Stop button released capture tracks, saved six transcript segments, generated notes, and restored the full window.
- Earlier isolated checks covered audio testing without creating a session, silence calibration, mute/pause/resume, corrections, evidence display, history, and repeated recovery without duplicate data.

## AI integration

- Codex with `gpt-6-luna` and medium effort generated validated summaries.
- Claude Code with `sonnet` and low effort generated validated summaries and a researched answer with two validated source URLs.
- OpenCode command construction and event parsing have unit coverage; an installed runtime was unavailable for a native check.
- Gemini CLI options and thinking-budget settings were checked against installed CLI help and schemas. Live generation was blocked by a service-side `UNSUPPORTED_CLIENT` authentication rejection in the test installation.
- Codex research availability has varied between checks. An unavailable search tool produces an unresolved answer and explanation. Current successful native research evidence uses Claude Code.
- No credentials or global CLI configuration were changed for these checks.

## Speech benchmarks

Eight real inferences were measured per configuration on a six-second public speech sample in a Windows x64 CPU environment:

| Threads | VAD | p50 ms | p95 ms | Mean RTF |
| --- | --- | ---: | ---: | ---: |
| 2 | Off | 1830 | 2114 | 0.315 |
| 2 | On | 2983 | 3693 | 0.493 |
| 4 | Off | 2143 | 2356 | 0.361 |
| 4 | On | 2351 | 2565 | 0.388 |
| 6 | Off | 1965 | 2386 | 0.347 |
| 6 | On | 2073 | 2238 | 0.351 |

These measurements do not establish a universal optimum. Six threads remain the default. Thirty-minute arrival simulations cycled measured short-inference timings and showed zero backlog at 5.5-second arrivals; they were not thirty minutes of inference or a live meeting test. Raw results are in [benchmarks](benchmarks/threads-results.json).

Generated noise produced no text in either mode. VAD rejected pure noise faster but slowed noisy speech without an observed accuracy gain, so it remains off by default.

The pinned backend remaps VAD segment timestamps but not word timestamps. VAD mode drops word timing and uses segment overlap handling, which can repeat boundary words. VAD off retains token-based overlap trimming.

## Build and remaining checks

- Earlier packaging checks verified application files, external schemas, production dependencies, resource checksums, and portable/installer output.
- The current UI and agent changes were tested in the development app; updated packaged executables were not built or run for these changes.
- Real Teams meetings, headset/Bluetooth operation, device hot-plug, cross-monitor changes, suspend, hard power loss, and sustained long meetings remain hardware validation tasks.
- TXT/Markdown content and failed-replacement preservation pass automated checks. Native Save As dialogs worked in earlier checks, but the most recent dialog automation did not complete reliably.
