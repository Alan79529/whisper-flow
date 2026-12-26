# WhisperFlow Engineering Rules & Guardrails

Applies to all human contributors and AI agents working in `whisper-flow` (referenced by `AGENTS.md`).

---

## 1. Architecture & Decoupling
1. **Model-Centric Companion**: WhisperFlow is the lean desktop companion for `whisper-cs-asr` (`xiaoli1234/whisper-cs-asr`). It communicates over standard local HTTP (`/health`, `/v1/models/switch`, `/v1/audio/transcriptions`, `/v1/feedback`, `/v1/feedback/hotwords`) and optionally integrates with Kora (`GET /v1/glossary`, `PUT /v1/asr/config`, short timeout, silent fallback when Kora is offline). Never hard-couple WhisperFlow to Kora's SQLite database or bloat the UI with unrelated features.
2. **Proxy Discipline**: All `reqwest::Client` instances talking to `127.0.0.1` MUST call `.no_proxy()`, and spawned local engine child processes MUST clear `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` (upper and lower case). External Hugging Face / `hf-mirror.com` download clients should NOT disable system proxy so proxied networks work seamlessly alongside automatic mirror fallback.
3. **Zero Console Flash on Windows**: Spawned Windows processes (`whisper-cs-asr`, `nvidia-smi`, `taskkill`) MUST use `CREATE_NO_WINDOW` (`0x0800_0000`), preferring `<repo>\.venv\Scripts\whisper-cs-asr-server.exe --model-path ...`, with stdout/stderr pumped into a bounded log ring buffer.
4. **Shared-Instance Coexistence**: Before spawning a managed engine, probe `/health`. If a healthy local `whisper-cs-asr` server is already listening on the target port, attach and reuse it without spawning a duplicate, and NEVER kill it when WhisperFlow exits.

## 2. Native Desktop & UX Discipline
5. **Non-Focus-Stealing Floating Pill**: The `#pill` window (`280 × 64`, transparent, frameless, bottom-center, minimal waveform) MUST NOT steal focus from the user's foreground editor/chat window. Auto-hide cleanly after `done` (`~1.8 s`) or `error` (`~2.8 s`).
6. **Auto-Start, Lazy-Wake & Hot-Switch Reliability**:
   - Default `auto_start_engine = true` with backwards-compatible `#[serde(default)]` settings upgrades.
   - If the user starts dictating while the managed engine is cold/stopped, automatically wake the engine and wait for `/health` before uploading the recorded WAV — never drop the user's first recording.
   - Switching models prefers in-place `POST /v1/models/switch` (which frees old VRAM before loading new weights under `_GpuGate`), falling back to managed restart only when talking to an older server.
7. **Model-Amplifying Prompt Discipline**:
   - Enforce a strict `<= 220` token budget when combining custom prompt, Kora glossary, and M4 feedback hotwords.
   - Respect App-Aware context (`app_aware_context`): suppress technical glossary injection in casual chat apps to prevent over-biasing, while keeping full glossary + Step A spelling normalization in technical apps.
8. **Human-Friendly Bilingual Copy & Errors**:
   - Full `zh-CN` (default) and `en` coverage across both Pill and Dashboard with zero unused i18n keys.
   - Never expose raw `reqwest` URL errors or raw stack traces in the UI; map connect/timeout/429/503/download/SHA256 failures to actionable localized text.
   - Display readable model names (`v6-large-v3-pro`, `v5-turbo-fast`, `exp13_v6_large_v3_grpo`), never generic `ct2_int8_fp16` leaf directory names or Windows `\\?\` verbatim prefixes, and never hardcode a specific GPU model name in UI copy.
9. **Safe Clipboard & Auto-Paste**: Always back up existing clipboard content before writing the transcript, allow a brief settle delay before simulating `Ctrl+V`, and optionally restore the original clipboard afterwards.
10. **Tray Lifecycle & Zero Orphan GPU Processes**: Closing the `main` window hides it to the Windows System Tray; quitting via Tray / `RunEvent::Exit` MUST terminate any WhisperFlow-owned engine process tree (`taskkill /PID <pid> /T /F` on Windows) so GPU VRAM is freed immediately.

## 3. Tauri v2 Contract & Code Quality
11. **Rust Safety & Lint Gate**: Keep `#![forbid(unsafe_code)]` in `src-tauri/src/lib.rs`. Every commit must pass `cargo test` and `cargo clippy --all-targets -- -D warnings` with 0 warnings.
12. **Tauri v2 Command Parameter Naming**: Verify Rust `#[tauri::command]` names and `rename_all = "snake_case"` signatures match `src/api/tauri.ts` 1-to-1.
13. **Frontend Verification Gate**: Every frontend change must pass `npm run typecheck`, `npm test`, and `npm run build` with 0 errors.
14. **Real End-to-End Verification Before Handoff**: Before delivering a release, verify real local GPU `/health` telemetry, live `v5 ↔ v6` hot-switching (no double VRAM spike), and clean installer/binary build on Windows.
15. **Zero Runtime Bloat in Git**: Never commit `target/`, `dist/`, `node_modules/`, `%LOCALAPPDATA%\WhisperFlow\*`, or temporary `_cursor_*.md` files.
