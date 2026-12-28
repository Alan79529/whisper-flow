# WhisperFlow v0.2 Architecture — `whisper-cs-asr` v6.0 Companion Overhaul

> **Status**: Active Implementation (`feat/v6-companion-overhaul`)  
> **Model Contract**: `xiaoli1234/whisper-cs-asr` (`v6.0`, `manifest.json`)  
> **Companion Repos**: `D:\workspace\oss\whisper-cs-asr` (inference engine), `D:\workspace\oss\kora` (optional glossary & shared ASR consumer)

---

## 1. Product Positioning & Non-Bloat Principles

WhisperFlow is the **lightweight, industrial-grade desktop companion** for `whisper-cs-asr`. Its sole purpose is to maximize end-user dictation UX and amplify the local speech model's real-world accuracy without UI or architectural bloat:

1. **Flagship-First Onboarding**: Retire all legacy `exp07_dpo_grpo` / `v2_4way` / old path assumptions. Guide users to download official flagship CT2 packs from Hugging Face (`xiaoli1234/whisper-cs-asr`: `v6-large-v3-pro` default + `v5-turbo-fast`) with automatic `hf-mirror.com` fallback, GPU VRAM recommendation, resumable download, and SHA256 verification — or point to any local CT2 model folder / external OpenAI-compatible ASR API.
2. **Apple HIG 4-State Dynamic Island**: Single frameless, transparent, always-on-top `island` window (`156×36` Idle / `320×56` Active & Done Toast / `380×440` Expanded Drawer) anchored at top or bottom center, keeping `focusable = false` outside the user-opened drawer so auto-paste never steals cursor focus.
3. **Model-Amplifying Software Features**:
   - **In-Place Hot-Switch (`POST /v1/models/switch`)**: Free old model VRAM before loading new weights under `_GpuGate` — zero double-VRAM spike on 8 GB GPUs.
   - **Prompt Budget & Dual-Channel Hotwords**: Merge Kora glossary + M4 feedback hotwords + custom prompt strictly within `<= 220` tokens; pass both `prompt` and `hotwords`, plus `language` (`zh` / `en` / `auto`) and `glossary_postprocess` (Step A toggle).
   - **App-Aware Context**: Automatically disable technical glossary injection in casual chat apps (e.g. WeChat, QQ) to prevent false-positive bias, while enabling full glossary injection in IDEs, terminals, browsers, and Kora.
   - **Shared-Instance Coexistence with Kora**: Reuse an already-running local `whisper-cs-asr` server without spawning a duplicate or killing it on exit; provide one-click `PUT /v1/asr/config` sync to Kora (`http://127.0.0.1:7788`) so both apps share one VRAM footprint.
   - **M4 Audio + Text Flywheel**: Optionally retain a bounded rolling local cache (30 clips) of 16 kHz WAVs so M4 corrections upload `(audio, asr_raw, user_corrected)` via multipart `POST /v1/feedback` for future local Personal LoRA training (cleaned up immediately on item delete or clear history).

---

## 2. Cross-Repo Contract Changes

### 2.1 `whisper-cs-asr` Server Enhancements
- `GET /health`: Add `model_path` alongside `loaded`, `model`, `device`, `compute_type`, `vram_mb`, `cold_start_sec`, `speaker_encoder`.
- `POST /v1/models/switch`:
  - Request JSON: `{ "model_path": "<path>", "model_name": "<optional readable name>" }`
  - Runs serialized under `_GpuGate`.
  - No-op fast path if normalized `model_path` is already loaded.
  - Otherwise releases `self._model`, sets `self._loaded = False`, runs `gc.collect()` (and `torch.cuda.empty_cache()` only if `torch` is already imported), then loads the new `WhisperModel`.
  - Returns `200` with updated `health_snapshot()`; returns `400` for invalid/missing `model.bin`, `429` if GPU queue is full, `500` on load failure (leaving `loaded = false`).
- `POST /v1/audio/transcriptions`:
  - Accept optional `glossary_postprocess: bool | None = Form(None)` to override `settings.glossary_postprocess` per request.

### 2.2 `whisper-flow` Modular Architecture
- **Rust (`src-tauri/src/`, `#![forbid(unsafe_code)]`)**:
  - `config.rs`: v0.2 settings schema (`language`, `glossary_postprocess`, `feedback_hotwords_enabled`, `app_aware_context`, `hub_repo_id`, `preferred_mirror`, `retain_feedback_audio`), rolling audio cache cleanup, `DEFAULT_REPO_PATH = D:\workspace\oss\whisper-cs-asr`.
  - `models.rs`: HF `manifest.json` client + offline fallback catalog, GPU VRAM probe (`nvidia-smi`), mirror selection + HTTP Range resumable downloader + SHA256 verification, local CT2 discovery with real disk size & flagship tier mapping.
  - `context.rs`: Foreground app classification (`Tech` / `Chat` / `General`, zero `unsafe`) + deterministic `<= 220` token prompt/hotwords budgeter.
  - `engine.rs`: Rich `/health` telemetry, `managed_by_self` ownership tracking (shared-instance safe), in-place hot-switch with managed-restart fallback, `/v1/feedback/hotwords` pull, multipart audio+text M4 feedback, Kora `PUT /v1/asr/config` sync.
  - `lib.rs`: Clean Tauri command wiring, foreground context capture at recording start, audio cache persistence.
- **Frontend (`src/`)**:
  - `DynamicIsland.tsx`: 4-state obsidian frosted glass shell (`Idle`, `Active`, `Toast`, `Expanded`) with Apple spring morphing, top/bottom center drag-to-snap, and `Esc` / outside-blur dismissal.
  - Modular drawer panels (`src/components/island/`): `IslandVoicePanel.tsx` (dual-flagship `v6 Pro` / `v5 Fast` hot-switch & download, speaker voiceprint quick-enroll, denoise, `:18000` engine control), `IslandHistoryPanel.tsx` (compact preview, expand, copy, re-paste, M4 correction), `IslandSettingsPanel.tsx` (hotkey/trigger, dock snap, paste, folded Kora/mirror/local-model/logs).
  - Purge all legacy `Dashboard` / `FloatingPill` files, dead i18n keys (enforced by automated Vitest ratchet), hardcoded `RTX 4060` / `exp07_dpo_grpo` strings, and duplicate error-formatting code.

---

## 3. Quality Gates
- `whisper-cs-asr`: `pytest tests/test_server.py tests/test_server_stress.py` — 0 failures.
- `whisper-flow` Rust: `#![forbid(unsafe_code)]`, `cargo test`, `cargo clippy --all-targets -- -D warnings` — 0 warnings.
- `whisper-flow` Frontend: `npm run typecheck`, `npm test`, `npm run build` — 0 errors.
- Live E2E smoke test on real local GPU: `/health` telemetry + live `v5 ↔ v6` in-place hot-switch verifying single VRAM footprint.
