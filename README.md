# WhisperFlow

Desktop dictation for Chinese–English code-switching. Hold a global hotkey, speak, and WhisperFlow transcribes on a local **whisper-cs-asr** GPU server, then pastes at the caret. A floating Dynamic Island pill shows recording, transcribing, pasted, and error states. The dashboard is a bilingual (简体中文 / English) macOS-style control surface for history, hotkeys, Kora glossary sync, and an Ollama-style voice engine.

WhisperFlow 是中英夹杂口授桌面端：全局快捷键录音，本地 `whisper-cs-asr` 转写，自动粘贴到当前光标。悬浮胶囊显示录音 / 转写 / 已粘贴 / 错误。主界面可切换简体中文与 English，管理历史、快捷键、Kora 热词和本机语音引擎。

## Features 功能

- Global hotkey dictation (default `Alt+Space`) with **toggle** or **push-to-talk**
- Auto-paste at the caret, optional clipboard restore
- Floating 280×64 pill: live waveform, timer, cancel
- History with RTX 4060 latency, copy, delete, and **M4 flywheel** corrections (`POST /v1/feedback`)
- Kora glossary sync (`http://127.0.0.1:7788/v1/glossary`) injected into the ASR prompt
- Managed local engine (port `18000`) or an external ASR URL
- Spectral denoise + optional speaker profile
- Universal Agent Skill at `skills/whisper-flow/SKILL.md`

- 全局快捷键听写（默认 `Alt+Space`），支持按一下切换 / 按住说话
- 自动粘贴到光标，可恢复原剪贴板
- 280×64 悬浮胶囊：波形、计时、取消
- 历史记录含推理时延、复制、删除、纠错回流 M4
- Kora 知识库热词联动
- 本机一键托管或外部 URL
- 频谱降噪与声纹档案
- Agent Skill：`skills/whisper-flow/SKILL.md`

## Requirements 环境

- Node.js 20+
- Rust (stable) + [Tauri CLI 2](https://v2.tauri.app/start/prerequisites/) (`cargo install tauri-cli --version "^2"`)
- Windows 10/11 (current target)
- Optional: local [whisper-cs-asr](../whisper-cs-asr) repo with a CTranslate2 model such as `exp07_dpo_grpo`
- Optional: Kora / dsh-pkb at `http://127.0.0.1:7788`

## Install 安装

```bash
npm install
```

Dev UI only (Vite on port **5174**):

```bash
npm run dev
```

Desktop app (starts Vite, then the Tauri windows + tray):

```bash
cargo tauri dev
```

Production web build (the step Tauri `beforeBuildCommand` runs):

```bash
npm run typecheck
npm test
npm run build
```

NSIS installer:

```bash
cargo tauri build
```

Settings and history live under `%LOCALAPPDATA%\WhisperFlow\`.

配置与历史保存在 `%LOCALAPPDATA%\WhisperFlow\`。

## Global shortcut 全局快捷键

| Mode | Behavior |
| --- | --- |
| Toggle（按一下切换） | Press `Alt+Space` to start recording; press again to stop, transcribe, and paste |
| Push-to-talk（长按说话） | Hold `Alt+Space` to talk; release to transcribe and paste |

Presets in the dashboard: `Alt+Space`, `Ctrl+Shift+Space`, `Alt+Q`, `F9`, plus a custom shortcut. If registration fails, WhisperFlow keeps the previous hotkey and shows the error.

The tray icon also exposes Start/Stop Dictation, Open Dashboard, Start/Stop Voice Engine, and Quit. Closing the dashboard hides it; the app stays in the tray.

系统托盘可开始/停止听写、打开面板、启停语音引擎。关闭主窗口只是隐藏，进程仍在托盘中。

## Voice engine 语音引擎

**Managed Local** launches `whisper-cs-asr` from the configured repo path (default `D:\VscodeProject\Python\Project\whisper-cs-asr`) on `127.0.0.1:18000`. WhisperFlow prefers `.venv\Scripts\whisper-cs-asr-server.exe`, then venv Python `-m whisper_cs_asr.server`, then `uv run whisper-cs-asr-server`.

**External / Remote URL** points at an already running server. Use **Check Health** against `GET /health`.

Discover models under `D:\hf_cache\exported\v2_4way` (and related roots). `exp07_dpo_grpo` is marked recommended.

## Kora integration 知识库热词

Enable **Kora 知识库热词联动**, set `kora_server_url` (default `http://127.0.0.1:7788`), and **测试拉取热词 / Test Glossary**. WhisperFlow reads `/v1/glossary` and prepends terms such as `Multi-UAV, MEC, MAPPO` to the transcription prompt together with your custom prompt.

If Kora is offline, dictation still runs; the glossary is simply empty.

Kora 离线时听写仍可用，只是没有热词。

## Agent Skill

Any agent can call the same stack WhisperFlow uses:

- HTTP: `/health`, `POST /v1/audio/transcriptions`, `POST /v1/feedback`, WebSocket `/v1/audio/stream`
- stdio MCP: `uv run python -m whisper_cs_asr.mcp_server --server-url http://127.0.0.1:18000`

Copy `skills/whisper-flow/SKILL.md` into Cursor / Claude Code / Antigravity skill directories, or point the agent at this repository path.

任意 Agent 都可按 Skill 文档调用同一套 HTTP / MCP 接口；Kora 热词可写进 `prompt`。

## Frontend scripts

| Script | Command |
| --- | --- |
| `npm run dev` | Vite on port 5174 |
| `npm run typecheck` | `tsc --noEmit` |
| `npm test` | `vitest run` |
| `npm run build` | `vite build` → `dist/` |
