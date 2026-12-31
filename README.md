<div align="center">

<img src="docs/assets/whisperflow-hero.jpg" alt="WhisperFlow — Speak naturally. Paste anywhere. 100% local." width="100%" />

# WhisperFlow

**The Apple HIG Dynamic Island voice dictation companion for Windows.**

*Press a global hotkey anywhere on Windows, speak naturally in Chinese, English, or code-switching technical speech, and watch WhisperFlow transcribe locally on your GPU and paste cleanly at your active cursor — without ever stealing window focus, opening a bulky window, or sending a single audio frame to the cloud.*

[![CI](https://img.shields.io/github/actions/workflow/status/Alan79529/whisper-flow/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/Alan79529/whisper-flow/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Alan79529/whisper-flow?style=flat-square&label=Release&color=0a84ff)](https://github.com/Alan79529/whisper-flow/releases/latest)
[![Scoop](https://img.shields.io/badge/Scoop-whisper--flow-38bdf8?style=flat-square)](#start-in-30-seconds)
[![License: MIT](https://img.shields.io/badge/license-MIT-34c759?style=flat-square)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-%23!%5Bforbid(unsafe__code)%5D-1d1d1f?style=flat-square&logo=rust&logoColor=white)](src-tauri/src/lib.rs)
[![Tauri 2](https://img.shields.io/badge/Tauri%202-React%2019-0a84ff?style=flat-square&logo=tauri&logoColor=white)](src-tauri/tauri.conf.json)
[![Models](https://img.shields.io/badge/whisper--cs--asr-v6%20Pro%20%C2%B7%20v5%20Fast-7c3aed?style=flat-square)](https://huggingface.co/xiaoli1234/whisper-cs-asr)
[![Term Recall](https://img.shields.io/badge/Tech%20Term%20Recall-95.29%25%20%C2%B7%200%25%20Halluc-0d9488?style=flat-square)](#official-dual-flagship-models)
[![Privacy](https://img.shields.io/badge/Cloud%20API%20Keys-Zero%20Required-10b981?style=flat-square)](#architecture)
[![Kora](https://img.shields.io/badge/Kora%20Ecosystem-Shared%20%3A18000%20VRAM-f59e0b?style=flat-square)](https://github.com/Alan79529/kora)

**English** · [简体中文](README_zh-CN.md) · [Download v0.2.0](https://github.com/Alan79529/whisper-flow/releases/tag/v0.2.0) · [Official Model Hub (HF)](https://huggingface.co/xiaoli1234/whisper-cs-asr) · [Architecture](#architecture) · [Kora Ecosystem](https://github.com/Alan79529/kora) · [Agent Voice Skill](skills/whisper-flow/SKILL.md)

</div>

---

## Why WhisperFlow?

Most desktop voice dictation tools force an ugly trade-off: cloud apps stream your private work audio to remote servers and fail on Chinese–English engineering jargon, while local wrappers dump a cluttered `920×660` control window on startup and break your typing flow by stealing editor focus.

**WhisperFlow is built like a native macOS/iOS accessory engineered for Windows power users:**

- **Single-Window Apple HIG 4-State Dynamic Island**: No giant window on startup. WhisperFlow lives quietly as an obsidian frosted **`156×36 px`** capsule anchored at Top or Bottom center (drag `>6 px` to snap and remember). Press `Alt+Space` to morph smoothly into a **`320×56 px`** live waveform bar, confirm with a **`✓ Pasted`** toast for 1.5 s, or click to pull down a **`380×440 px`** drawer — then dismiss instantly on `Esc` or outside click.
- **Mathematically Non-Focus-Stealing &amp; Zero Hit-Blocker**: Idle, Active, and Toast modes keep `WS_EX_NOACTIVATE` (`focusable: false`) with tight physical bounds (`180×56` / `344×76`) serialized via lock-free `run_on_main_thread`. Your cursor stays locked inside VS Code, Cursor, Word, Notion, or WeChat — so auto-paste lands cleanly at the caret and restores your original clipboard automatically.
- **Dual-Flagship Local GPU Models &amp; Zero Double-VRAM Hot-Switch**: Powered by [`xiaoli1234/whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr) (`v6 Pro` 32-layer &amp; `v5 Fast` 4-layer CTranslate2 `int8_float16`). Automatic GPU VRAM recommendation, resumable Hugging Face + `hf-mirror.com` downloads with SHA256 verification, and in-place `POST /v1/models/switch` that frees old VRAM before loading new weights — zero VRAM spikes on 8 GB GPUs.
- **App-Aware Glossary, CAM++ Voiceprint Gate &amp; M4 Flywheel**: Detects your foreground app to inject domain terms (`<= 220` tokens) in IDEs/terminals while suppressing bias in casual chat apps; enroll your voice in **4 seconds** to filter background speakers (`0.00%` EER CAM++ ONNX); edit any history row inline to feed `(audio, raw, corrected)` straight into the local M4 Personal LoRA flywheel.

---

## See WhisperFlow in Action

<p align="center">
  <img src="docs/assets/preview-island-4states.png" alt="WhisperFlow 4-State Apple HIG Dynamic Island — Idle, Active Waveform, Done Toast & Expanded Drawer" width="100%" />
</p>
<p align="center">
  <sub><b>4-State Apple HIG Dynamic Island</b> — Quiet <code>156×36</code> Idle capsule morphs smoothly into <code>320×56</code> live 16 kHz RMS waveform + CAM++ voiceprint indicator on hotkey, confirms with a <code>✓ Pasted</code> summary toast, and expands into a focused <code>380×440</code> Segmented Drawer on click.</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="docs/assets/preview-editor-overlay.png" alt="Zero-Focus-Stealing Dictation Overlay Over Active Editor" width="100%" />
      <p align="center"><sub><b>Zero-Focus-Steal Dictation</b> — Floats cleanly above your IDE with <code>WS_EX_NOACTIVATE</code>, injects App-Aware technical glossary terms, pastes directly at the active caret, and restores your clipboard.</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/preview-drawer-voice.png" alt="Dual-Flagship Model Hot-Switch & 4-Second Voiceprint Quick Enrollment" width="100%" />
      <p align="center"><sub><b>Dual Flagships &amp; 4s Voiceprint Enroll</b> — Cleanly exposes only <code>v6 Pro</code> &amp; <code>v5 Fast</code> (zero experimental clutter), 4-second CAM++ speaker enrollment, spectral denoise, and shared <code>:18000</code> engine telemetry.</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="docs/assets/preview-drawer-history.png" alt="Compact Dictation History, 1-Click Re-Paste & M4 Correction Flywheel" width="100%" />
      <p align="center"><sub><b>Compact History, Re-Paste &amp; M4 Flywheel</b> — 1-line previews, inline full-text expand, 1-click copy or focus-returning <b>Re-Paste</b>, and inline M4 correction upload with bounded 30-clip WAV cache.</sub></p>
    </td>
    <td width="50%">
      <img src="docs/assets/preview-drawer-settings.png" alt="Hotkey Presets, Top/Bottom Dock & Folded Advanced Settings" width="100%" />
      <p align="center"><sub><b>Calm Folded Settings</b> — Global shortcut presets, Toggle vs. Push-to-Talk, Top/Bottom center dock switcher, clipboard restore, and neatly folded Kora sync, mirror, and local model directory controls.</sub></p>
    </td>
  </tr>
</table>

---

## Architecture

<p align="center">
  <img src="docs/assets/whisperflow-architecture.png" alt="WhisperFlow v0.2 Architecture — Single-Window Dynamic Island, Zero-Unsafe Rust Core, whisper-cs-asr v6.0 Local GPU Engine, M4 Flywheel & Kora Coexistence" width="100%" />
</p>

WhisperFlow separates native desktop ergonomics from GPU speech inference cleanly across four layers (`#![forbid(unsafe_code)]` Rust + Tauri 2 + React 19 + local HTTP):

1. **Single-Window Dynamic Island Shell (`Tauri 2 + React 19`)** — One frameless, transparent, always-on-top `island` window with tight per-state physical bounds (`180×56` / `344×76` / `404×468`), Apple spring transitions (`cubic-bezier(0.32, 0.72, 0, 1)`), debounced Win32 `WindowEvent::Moved` dock snapping, and automatic focus restoration on `Esc` or blur.
2. **Zero-Unsafe Native Core (`src-tauri/src/`)** — `audio.rs` (cpal 16 kHz anti-aliased capture + live RMS meter), `paste.rs` (text/image clipboard backup + RAII `Ctrl+V` guard + restore), `context.rs` (zero-`unsafe` foreground app classifier + `<= 220` token budgeter), `models.rs` (GPU VRAM probe + resumable `hf-mirror.com` SHA256 downloader), and `engine.rs` (`.no_proxy()` loopback client + managed/shared process manager).
3. **Local GPU Speech Engine (`whisper-cs-asr v6.0` on `:18000`)** — CTranslate2 `int8_float16` dual-flagship inference with `_GpuGate` in-place `POST /v1/models/switch`, CPU CAM++ ONNX speaker gate, and Step A deterministic spelling normalization.
4. **Personal Flywheel &amp; Optional Kora Link (`:7788` ↔ `:18000`)** — Rolling 30-clip local WAV cache for multipart M4 feedback (`POST /v1/feedback`), plus zero-duplicate-VRAM shared coexistence and live glossary injection with [Kora](https://github.com/Alan79529/kora).

---

## Official Dual-Flagship Models

Hosted openly at [`xiaoli1234/whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr) (`manifest.json`, CTranslate2 `int8_float16`) with automatic `hf-mirror.com` fallback and SHA256 verification. All metrics measured locally on a single **RTX 4060** GPU:

| Flagship Model | Architecture | Disk / VRAM | Latency | Tech `PD` MER ↓ | Term Recall ↑ | Real `.m4a` MER ↓ | Halluc ↓ | Best For |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **`v6 Pro`** *(`v6-large-v3-pro`, Default)* | 32-layer Large-v3 (`GRPO + Step A`) | ~1.48 GB / **~2.0 GB** | ~1.0 s | **8.06%** | **95.29%** | 8.74% | **0.00%** | 8 GB+ GPUs, maximum Chinese–English &amp; noisy-room accuracy |
| **`v5 Fast`** *(`v5-turbo-fast`)* | 4-layer Turbo (`SFT + Step A`) | ~781 MB / **~1.4 GB** | **~0.45 s** | 9.13% | 92.94% | **7.86%** | **0.00%** | 4–6 GB GPUs, ultra-fast frequent dictation |

WhisperFlow probes your local GPU VRAM automatically and supports **three zero-lock-in ways to connect**:
1. **Official Model Hub** — 1-click download (`huggingface.co` with automatic `hf-mirror.com` China mirror fallback + HTTP Range resume + SHA256 verify) and instant in-place hot-switching.
2. **Local CT2 Folder** — Point directly to any local CTranslate2 model folder from folded Settings.
3. **External / Remote API** — Connect to any running `whisper-cs-asr` or OpenAI-compatible `/v1/audio/transcriptions` server.

---

## How WhisperFlow Compares

| Capability | **WhisperFlow v0.2** | Superwhisper | Windows Voice (`Win+H`) | Cloud Dictation Apps |
| :--- | :---: | :---: | :---: | :---: |
| Native Windows 10/11 Apple HIG Dynamic Island | **Yes (4-state)** | macOS / iOS only | Floating legacy bar | Heavy window |
| 100% Local GPU &amp; Zero Cloud Audio Upload | **Yes** | Mixed | Cloud required | Cloud only |
| Never steals editor focus (`WS_EX_NOACTIVATE`) | **Yes** | Yes (macOS) | Partial | Often breaks |
| Chinese–English Code-Switching Tech Accuracy | **95.29% TermRec** | Generic Whisper | Weak on mixed terms | Variable |
| In-Place Dual-Flagship Hot-Switch (Zero VRAM Spike) | **Yes (`v6 ↔ v5`)** | Reloads | No | N/A |
| 4-Second CAM++ Voiceprint Background Filtering | **Yes (`0.00%` EER)** | No | No | Rare |
| App-Aware Context + Shared VRAM with Kora | **Yes (`:18000`)** | Modes (manual) | No | No |
| Open-Source Rust (`#![forbid(unsafe_code)]`) + M4 LoRA | **Yes (MIT)** | Proprietary | Proprietary | Proprietary |

---

## Start in 30 Seconds

1. **Install**: Download and run `WhisperFlow_0.2.0_x64-setup.exe` (`4.18 MiB`) from [GitHub Releases v0.2.0](https://github.com/Alan79529/whisper-flow/releases/tag/v0.2.0) (verified via `SHA256SUMS.txt`). The same release also ships the bundled/standalone `whisper-flow-doctor.exe` (`4.02 MiB`) diagnostics CLI (`whisper-flow-doctor --json --skip-sha256`). `v0.2.0` is published and `bucket/whisper-flow.json` already contains verified real SHA256 hashes, so you can also install via [Scoop](https://scoop.sh):
   ```powershell
   scoop bucket add whisper-flow https://github.com/Alan79529/whisper-flow
   scoop install whisper-flow/whisper-flow
   ```
   or build directly from source below.
2. **Pick Your Flagship**: Click the quiet **`156×36`** Dynamic Island capsule at the top center of your screen → click **Download** on **`v6 Pro`** (recommended for 6 GB+ VRAM) or **`v5 Fast`** (4–6 GB VRAM).
3. **Dictate Anywhere**: Focus any app (VS Code, Cursor, Chrome, Notion, WeChat), press **`Alt+Space`** (configurable to `F9`, `Ctrl+Shift+Space`, Toggle or Push-to-Talk), speak naturally, and press again — WhisperFlow transcribes locally, pastes cleanly at your cursor, and restores your clipboard.

> **Using an AI Coding Agent?** WhisperFlow ships a reusable Agent Voice Skill at [`skills/whisper-flow/SKILL.md`](skills/whisper-flow/SKILL.md).

---

## Shared Local Voice Ecosystem *(Optional · Zero Duplicate VRAM)*

Running WhisperFlow alongside [**Kora**](https://github.com/Alan79529/kora) (Personal Context OS) and [**`whisper-cs-asr`**](https://huggingface.co/xiaoli1234/whisper-cs-asr) gives both apps a unified offline voice brain on a **single GPU footprint**:

- **Automatic Shared-Instance Reuse (`127.0.0.1:18000`)**: Before spawning a managed engine, WhisperFlow probes `/health`. If Kora or a local terminal already started `whisper-cs-asr`, WhisperFlow attaches seamlessly without spawning a duplicate — and **never kills externally owned servers on exit**.
- **One-Click Kora Sync (`PUT /v1/asr/config`)**: Point Kora straight to WhisperFlow's running `:18000` server from **Settings → Accuracy &amp; Glossary → Sync to Kora**.
- **Live Vault Domain Glossary (`GET /v1/glossary`)**: Automatically pulls your Kora domain terms into WhisperFlow's `<= 220`-token prompt/hotwords budget when dictating in technical apps, and silently skips Kora when offline.

---

## Verified Real-Machine Engineering Gates (`v0.2.0`)

Verified on compiled Windows x64 release binaries (`#![forbid(unsafe_code)]` Rust + Tauri 2 + React 19):

| Gate | Measured Result |
| :--- | :--- |
| Rust unit &amp; concurrency test suite (`cargo test`) | **`116 / 116 PASS`** (`71` unit + `25` zero-sleep `state_machine_races` + `8` recorded `http_contracts` + `7` `doctor_checks` + `5` `repo_contracts` covering 1-to-1 Tauri command parity, `#![forbid(unsafe_code)]`, and `docs/rules.md` matrix) |
| Rust lint &amp; memory safety (`clippy --all-targets -- -D warnings`) | **0 warnings · `#![forbid(unsafe_code)]`** |
| Frontend suite (`tsc --noEmit`, `vitest run`, `vite build`) | **`20 / 20 PASS`** (4 states, drag threshold, startup race ratchet, doctor diagnostics UI, **0 unused i18n keys**) |
| Live Windows 150% DPI (`144 DPI`) focus &amp; HWND audit | Idle **`180×56`** (`WS_EX_NOACTIVATE=True`, `FOCUS_STOLEN=False`) → Click **`404×468`** (`FOCUSED=True`) → `Esc` **`180×56`** (`FOCUS_RETURNED=True`) |
| Release artifacts &amp; CI smoke (`WhisperFlow_0.2.0_x64-setup.exe` / `whisper-flow-doctor.exe`) | **`4.18 MiB`** NSIS installer + **`4.02 MiB`** standalone doctor CLI, verified end-to-end by `scripts/smoke-release.ps1` on `windows-latest` (SHA256, silent install/payload, doctor JSON, 3s live launch, zero orphans, clean uninstall) |

---

<details>
<summary><b>Build from Source &amp; Storage Paths (Developers)</b></summary>

### Prerequisites
- **Windows 10 / 11** (x64)
- **Rust** (stable) + **Node.js 20+** + [Tauri 2 Prerequisites](https://v2.tauri.app/start/prerequisites/)
- Local [`whisper-cs-asr`](https://huggingface.co/xiaoli1234/whisper-cs-asr) inference engine (default repo path `D:\workspace\oss\whisper-cs-asr`) or any external OpenAI-compatible ASR endpoint
- *(Optional)* [Kora](https://github.com/Alan79529/kora) running on `http://127.0.0.1:7788`

### Commands

```powershell
# 1. Install frontend dependencies
npm ci

# 2. Frontend verification gates
npm run typecheck
npm test
npm run build

# 3. Rust verification gates (zero unsafe, zero clippy warnings)
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
cd ..

# 4. Run desktop app in development mode
npx --yes @tauri-apps/cli@2 dev

# 5. Build Windows release binary, NSIS installer & standalone doctor CLI
npx --yes @tauri-apps/cli@2 build --bundles nsis
cargo build --release --manifest-path src-tauri/Cargo.toml --bin whisper-flow-doctor

# 6. Run local diagnostics & real-artifact release smoke verification before tagging
src-tauri\target\release\whisper-flow-doctor.exe --json --skip-sha256
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/smoke-release.ps1 -StageFromTarget

# 7. Sync Scoop manifest hashes from the published GitHub Release SHA256SUMS.txt
gh release download v0.2.0 -p SHA256SUMS.txt
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/update-scoop-manifest.ps1 -Version 0.2.0 -ChecksumsPath SHA256SUMS.txt
```

`v0.2.0` release assets and Scoop sync are automated on `v*` tag push via [`.github/workflows/release.yml`](.github/workflows/release.yml), so manual step 7 is only for fallback or local verification.

### Local Storage Paths

| Data | Location |
| :--- | :--- |
| **Settings &amp; Dock State** | `%LOCALAPPDATA%\WhisperFlow\settings.json` |
| **Dictation History (up to 100 items)** | `%LOCALAPPDATA%\WhisperFlow\history.json` |
| **Downloaded Official CT2 Models** | `%LOCALAPPDATA%\WhisperFlow\models\` |
| **Rolling M4 Audio Cache (max 30 clips)** | `%LOCALAPPDATA%\WhisperFlow\audio_cache\` |

</details>

---

## License

MIT License — see [LICENSE](LICENSE) for details.

<div align="center">
  <sub>Built with Rust, Tauri 2, React 19, and <code>whisper-cs-asr</code>. If WhisperFlow speeds up your daily writing, consider giving it a ⭐.</sub>
</div>
