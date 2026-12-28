# WhisperFlow

Lightweight desktop dictation companion for **[whisper-cs-asr](https://huggingface.co/xiaoli1234/whisper-cs-asr)** (Chinese–English code-switching ASR). Press a global hotkey, speak, and WhisperFlow transcribes locally on your GPU and pastes cleanly at the active cursor — anchored in a single Apple HIG **4-state Dynamic Island** (`156×36` Idle / `320×56` Active & Toast / `380×440` Expanded Drawer), with dual-flagship hot-switching, voiceprint quick enrollment, App-Aware glossary budgeting, and optional Kora coexistence.

WhisperFlow 是开源中英混说语音模型 **`whisper-cs-asr` v6.0** 的轻量桌面伴侣应用：全局快捷键录音、本地 GPU 推理、自动粘贴到当前光标；提供官方模型中心（Hugging Face + 国内 `hf-mirror.com` 自动回退与 SHA256 校验）、单卡无峰值显存热切换、前台应用感知词表、Kora 共享显存联动与 M4 纠错飞轮。

---

## Official Flagship Models 官方旗舰模型

Hosted at [`xiaoli1234/whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr) (`manifest.json`, CTranslate2 `int8_float16`):

| Model ID | Tier | Architecture | Size | VRAM (Min / Rec) | Best For |
| :--- | :--- | :--- | :---: | :---: | :--- |
| **`v6-large-v3-pro`** *(Default)* | Pro (32D) | `whisper-large-v3` (`exp13` + Step A) | ~1.48 GB | 3.0 / 6.0 GB | 8 GB+ GPU primary high accuracy, strong Chinese semantics & noisy rooms |
| **`v5-turbo-fast`** | Fast (4D) | `whisper-large-v3-turbo` (`exp10` + Step A) | ~781 MB | 2.0 / 4.0 GB | Ultra-fast dictation, 4–6 GB GPUs, low-latency frequent input |

WhisperFlow automatically probes your local GPU VRAM on launch, recommends the matching flagship tier, and supports **three clean ways to connect**:
1. **Official Model Hub** — 1-click download from Hugging Face / `hf-mirror.com` (resumable + SHA256 verified) and instant in-place hot-switch.
2. **Local Model Folder** — Point directly to any local CTranslate2 directory (automatically discovers pre-exported weights with real disk sizes).
3. **External / Remote API** — Connect to any already-running `whisper-cs-asr` or OpenAI-compatible `/v1/audio/transcriptions` server.

---

## Core Capabilities 核心能力

- **Global Hotkey + Apple HIG 4-State Dynamic Island**: Default `Alt+Space`, supports **Toggle** or **Push-to-Talk**, non-focus-stealing `156×36` Idle / `320×56` Active & Done Toast capsule (tight physical window `180×56` / `344×76`, drag-to-snap top/bottom center), `380×440` Expanded Drawer (`404×468`), and auto-paste with clipboard backup & restore.
- **In-Place Model Hot-Switching (`POST /v1/models/switch`)**: Safely frees old GPU VRAM before loading new weights under a single-GPU lock — no double-VRAM spike on 8 GB GPUs.
- **App-Aware Context & `<= 220` Token Budget**: Automatically injects Kora glossary + M4 personal hotwords + custom prompt in technical apps (Cursor, VS Code, Terminal, Kora), and suppresses technical glossary bias in casual chat apps (WeChat, QQ, etc.).
- **Step A Zero-Hallucination Spelling Repair**: Per-request `glossary_postprocess` toggle for deterministic technical term casing/spelling normalization with 0% distractor insertion.
- **Shared-Instance Coexistence with Kora**: Automatically detects and reuses an already-running local `whisper-cs-asr` server (never kills externally owned servers on exit), plus 1-click **Sync to Kora** (`PUT /v1/asr/config`) so WhisperFlow and Kora share a single VRAM footprint.
- **M4 Audio + Text Flywheel**: Optionally caches up to 30 recent local 16 kHz WAV clips (deleted immediately when you delete/clear history) so corrections upload `(audio, asr_raw, user_corrected)` to `POST /v1/feedback` for local Personal LoRA fine-tuning.
- **Universal Agent Voice Skill**: [skills/whisper-flow/SKILL.md](skills/whisper-flow/SKILL.md).

---

## Development & Build 开发与构建

### Requirements
- Node.js 20+
- Rust (stable) + [Tauri CLI 2](https://v2.tauri.app/start/prerequisites/)
- Windows 10/11
- Local [`whisper-cs-asr`](../whisper-cs-asr) engine (default repo path `D:\workspace\oss\whisper-cs-asr`) or an external ASR endpoint
- Optional: [Kora](../kora) at `http://127.0.0.1:7788`

### Commands

```powershell
# Install frontend deps
npm install

# Frontend checks
npm run typecheck
npm test
npm run build

# Rust checks (zero unsafe, zero clippy warnings)
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings

# Run desktop app in dev mode
npx --yes @tauri-apps/cli@2 dev

# Build Windows NSIS installer
npx --yes @tauri-apps/cli@2 build
```

Settings, history, downloaded models, and optional rolling feedback audio cache live under `%LOCALAPPDATA%\WhisperFlow\`.
