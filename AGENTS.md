# AGENTS.md — WhisperFlow

WhisperFlow is a lean, standalone **Windows Superwhisper-style Global Hotkey Floating Voice Dictation Companion** (Tauri 2 + Rust + React 19 + Tailwind v4) for the local `whisper-cs-asr` v6.0 speech engine (`xiaoli1234/whisper-cs-asr`), with Official Model Hub downloads, in-place GPU model hot-switching, App-Aware glossary budgeting, optional Kora coexistence, and M4 audio+text feedback flywheel.

## Required Reading Before Editing
1. [docs/rules.md](docs/rules.md) — **Highest-priority Rule → Automated Enforcer matrix, UX/audio/paste gates, and human-judgment invariants**
2. [docs/v6-companion-architecture.md](docs/v6-companion-architecture.md) — v0.2 companion architecture & cross-repo contracts
3. [README.md](README.md) — Product overview, hotkeys, and user setup
4. [skills/whisper-flow/SKILL.md](skills/whisper-flow/SKILL.md) — Universal Agent Voice Skill contract

## Repository Map
- `src-tauri/src/audio.rs` — `cpal` 16 kHz mono PCM microphone capture, anti-aliased resampler, WAV encoder, live RMS waveform meter
- `src-tauri/src/paste.rs` — Clipboard backup (`arboard`), active-cursor `Ctrl+V` injection (`enigo`), optional clipboard restore
- `src-tauri/src/models.rs` — Official HF `manifest.json` catalog (`xiaoli1234/whisper-cs-asr`), GPU VRAM probe (`nvidia-smi`), `hf-mirror.com` fallback resumable downloader with SHA256 verification, local CT2 discovery
- `src-tauri/src/context.rs` — Zero-`unsafe` foreground app classification (`Tech` / `Chat` / `General`) & `<= 220`-token prompt/hotwords budgeter
- `src-tauri/src/engine.rs` — Managed/shared `whisper-cs-asr` process manager, rich `/health` telemetry, in-place `POST /v1/models/switch`, Kora glossary & `/v1/asr/config` sync, `/v1/audio/transcriptions` & multipart `/v1/feedback` HTTP client
- `src-tauri/src/config.rs` — Atomic JSON settings, 100-item history, and bounded 30-clip local feedback audio cache under `%LOCALAPPDATA%\WhisperFlow`
- `src-tauri/src/state_machine.rs` — Pure zero-I/O Dynamic Island / dictation / engine-ownership state machine (`focusable == Expanded`, blur grace, PTT, wake, paste, snap)
- `src-tauri/src/doctor.rs` — Local 6-check diagnostics (engine health, model SHA256, settings/history schema, proxy redaction, mic/GPU probes)
- `src-tauri/src/bin/whisper-flow-doctor.rs` — Zero-`unsafe` CLI wrapper for `--json` doctor reports and exit codes
- `src-tauri/src/lib.rs` — Tauri 2 commands, system tray, global shortcut (`Toggle` / `Push-to-Talk`), single-window Dynamic Island lifecycle (`idle` / `active` / `toast` / `expanded`), debounced dock snap, speaker quick-enroll & history re-paste
- `src-tauri/tests/` — Contract suites: `state_machine_races.rs`, `http_contracts.rs`, `doctor_checks.rs`, `repo_contracts.rs`
- `src/api/tauri.ts` — Frontend `invoke` / `invokeSafe` command names and snake_case wire keys; must stay 1-to-1 with Rust `#[tauri::command]` handlers
- `src/components/DynamicIsland.tsx` — Apple HIG 4-state obsidian frosted Dynamic Island (`156×36` Idle / `180×56` window, `320×56` Active & Toast / `344×76` window, `380×440` Expanded Drawer / `404×468` window)
- `src/components/island/` (`IslandVoicePanel`, `IslandHistoryPanel`, `IslandSettingsPanel`) — Bilingual (`zh-CN` / `en`) dual-flagship (`v6 Pro` / `v5 Fast`), voiceprint, history, and folded settings panels

## Core Non-Negotiable Guardrails (Summary of `docs/rules.md`)
- **Zero Unsafe Rust**: Keep `#![forbid(unsafe_code)]` in `src-tauri/src/lib.rs`, the doctor CLI, and contract test suites; 0 `clippy -D warnings`.
- **Never Steal Cursor Focus**: The single `island` window must stay `focusable: false` in `idle` / `active` / `toast` modes with tight physical bounds (zero oversized transparent click-blocker), enable focus ONLY in user-triggered `expanded` drawer mode, serialize native window ops via `run_on_main_thread` with zero locks held across Win32 calls, and cleanly return focus on collapse (`Esc`, outside blur, or dictation start).
- **Zero-Friction Engine Wake & Shared-Instance Safety**: Reuse an already-running local `whisper-cs-asr` server (never spawn duplicates or kill externally owned instances on exit); lazily auto-wake managed engine during dictation so the first recording is never dropped.
- **Safe Proxy Boundaries**: Loopback HTTP (`127.0.0.1`) MUST call `.no_proxy()`; external HF/mirror downloads respect system proxy and fall back cleanly to `hf-mirror.com`.
- **No Raw Developer Errors**: Translate all network/HTTP/download errors into friendly localized Chinese/English messages in the UI.
- **Clean Shutdown**: Closing `island` collapses to the quiet Idle capsule; Tray left-click toggles `expanded ↔ idle` (blocked during active recording); exiting via System Tray (`RunEvent::Exit`) terminates only WhisperFlow-owned child processes cleanly (no VRAM leaks).
- **Tauri Command Parity**: Rust generate-handler names and `rename_all = "snake_case"` wire keys must match `src/api/tauri.ts` 1-to-1.
- **Rules Matrix Integrity**: Every path and `path::fn_name` in `docs/rules.md` Section 1 must exist; no `TBD`/`TODO` placeholders.

## Verification Commands
```powershell
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
npm run typecheck && npm test && npm run build
npx --yes @tauri-apps/cli@2 build
```
