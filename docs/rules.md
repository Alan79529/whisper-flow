# WhisperFlow Engineering Rules & Guardrails

Applies to all human contributors and AI agents working in `whisper-flow` (referenced by `AGENTS.md`).

---

## 1. Architecture & Decoupling
1. **Product Independence**: WhisperFlow is an independent voice dictation client. It communicates with `whisper-cs-asr` over standard local HTTP (`/health`, `/v1/audio/transcriptions`, `/v1/feedback`) and optionally fetches domain hotwords from Kora (`GET /v1/glossary`, short `< 1 s` timeout, silent fallback when Kora is offline). Never hard-couple WhisperFlow to Kora's SQLite database.
2. **No Proxy Hijacking on Loopback**: All `reqwest::Client` instances talking to `127.0.0.1` MUST call `.no_proxy()`, and spawned local engine child processes MUST clear `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` (upper and lower case).
3. **Zero Console Flash on Windows**: Managed local `whisper-cs-asr` processes on Windows must be spawned with `CREATE_NO_WINDOW` (`0x0800_0000`), preferring `<repo>\.venv\Scripts\whisper-cs-asr-server.exe --model-path ...`, with stdout/stderr pumped into a bounded log ring buffer.

## 2. Native Desktop & UX Discipline
4. **Non-Focus-Stealing Floating Pill**: The `#pill` window (`280 × 64`, transparent, frameless, bottom-center) MUST NOT steal focus from the user's foreground editor/chat window. Auto-hide cleanly after `done` (`~1.8 s`) or `error` (`~2.8 s`).
5. **Auto-Start + Lazy-Wake Reliability**:
   - Default `auto_start_engine = true` (including backwards-compatible `#[serde(default = "default_true")]` when upgrading older `settings.json`).
   - If the user starts dictating while the managed engine is cold/stopped, automatically wake the engine and wait for `/health` before uploading the recorded WAV — never drop the user's first recording.
6. **Human-Friendly Bilingual Copy & Errors**:
   - Full `zh-CN` (default) and `en` coverage across both Pill and Dashboard.
   - Never expose raw `reqwest` URL errors (`error sending request for url (...)`) in the status bar; map connect/timeout/429/empty-audio failures to actionable localized text.
   - Display readable model names (`exp07_dpo_grpo`, `soup_dpo50_grpo50`), not generic `ct2_int8_fp16` leaf directory names, and strip Windows `\\?\` verbatim prefixes.
7. **Safe Clipboard & Auto-Paste**: Always back up existing clipboard text before writing the transcript, allow a brief settle delay before simulating `Ctrl+V`, and optionally restore the original clipboard afterwards.
8. **Tray Lifecycle & Zero Orphan GPU Processes**: Closing the `main` window hides it to the Windows System Tray; quitting via Tray / `RunEvent::Exit` MUST kill the entire managed engine process tree (`taskkill /PID <pid> /T /F` on Windows) so GPU VRAM is freed immediately.

## 3. Tauri v2 Contract & Code Quality
9. **Rust Safety & Lint Gate**: Keep `#![forbid(unsafe_code)]` in `src-tauri/src/lib.rs`. Every commit must pass `cargo test` and `cargo clippy --all-targets -- -D warnings` with 0 warnings.
10. **Tauri v2 Command Parameter Naming**: Remember Tauri v2 converts Rust `snake_case` command arguments to JS `camelCase` by default unless `#[tauri::command(rename_all = "snake_case")]` is explicitly specified. Always verify Rust command signatures match `src/api/tauri.ts` 1-to-1.
11. **Frontend Verification Gate**: Every frontend change must pass `npm run typecheck`, `npm test`, and `npm run build` with 0 errors.
12. **Real Installer Smoke Check Before Handoff**: Before delivering a new `WhisperFlow_*_x64-setup.exe`, verify fresh startup, automatic RTX 4060 engine wake, model discovery names, and global hotkey registration on Windows.
13. **Zero Runtime Bloat in Git**: Never commit `target/`, `dist/`, `node_modules/`, `%LOCALAPPDATA%\WhisperFlow\*`, or temporary `_cursor_*.md` files.
