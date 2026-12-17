# AGENTS.md — WhisperFlow

WhisperFlow is a standalone **Windows Superwhisper-style Global Hotkey Floating Voice Dictation Tray App** (Tauri 2 + Rust + React 19 + Tailwind v4) powered by the local RTX 4060 `whisper-cs-asr` server, with optional Kora glossary sync and M4 feedback flywheel.

## Required Reading Before Editing
1. [docs/rules.md](docs/rules.md) — **Highest-priority engineering, UX, audio/paste & release gates**
2. [README.md](README.md) — Product overview, hotkeys, and user setup
3. [skills/whisper-flow/SKILL.md](skills/whisper-flow/SKILL.md) — Universal Agent Voice Skill contract

## Repository Map
- `src-tauri/src/audio.rs` — `cpal` 16 kHz mono PCM microphone capture, resampler, WAV encoder, live RMS waveform meter
- `src-tauri/src/paste.rs` — Clipboard backup (`arboard`), active-cursor `Ctrl+V` injection (`enigo`), optional clipboard restore
- `src-tauri/src/engine.rs` — Ollama-style local `whisper-cs-asr` process manager, CT2 model discovery, Kora glossary client, `/v1/audio/transcriptions` & `/v1/feedback` HTTP client
- `src-tauri/src/config.rs` — Atomic JSON settings & 100-item history persistence under `%LOCALAPPDATA%\WhisperFlow`
- `src-tauri/src/lib.rs` — Tauri 2 commands, system tray, global shortcut (`Toggle` / `Push-to-Talk`), non-focus-stealing floating pill lifecycle
- `src/components/FloatingPill.tsx` — Transparent 280×64 Dynamic-Island capsule (`index.html#pill`)
- `src/components/Dashboard.tsx` — Bilingual (`zh-CN` / `en`) History, Hotkeys & Paste, and Voice Engine dashboard

## Core Non-Negotiable Guardrails (Summary of `docs/rules.md`)
- **Zero Unsafe Rust**: Keep `#![forbid(unsafe_code)]` in `src-tauri/src/lib.rs` and 0 `clippy -D warnings`.
- **Never Steal Cursor Focus**: The `#pill` overlay window must stay `focus: false`, `alwaysOnTop: true`, `skipTaskbar: true`, and must never call `set_focus()`, so auto-paste lands in the user's active app (Cursor, WeChat, Word, Chrome).
- **Zero-Friction Engine Wake**: Auto-start the managed local RTX 4060 engine on launch (when enabled) AND lazily auto-wake + wait for `/health` during dictation so the first recording never fails or gets lost.
- **No Raw Developer Errors**: Translate all `reqwest`/network/HTTP errors into friendly localized Chinese/English messages in the UI.
- **Clean Shutdown**: Closing `main` hides to System Tray; exiting the app (`RunEvent::Exit`) must terminate any managed Python GPU child process cleanly (no VRAM leaks).

## Verification Commands
```powershell
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
npm run typecheck && npm test && npm run build
npx --yes @tauri-apps/cli@2 build
```
