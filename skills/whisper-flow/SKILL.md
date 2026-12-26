---
name: whisper-flow
description: >-
  Call the local WhisperFlow / whisper-cs-asr v6.0 voice stack from any agent
  (Cursor, Claude Code, Antigravity). Use when transcribing Chinese-English
  audio, hot-switching between v5-turbo-fast and v6-large-v3-pro, injecting
  budgeted Kora domain glossary terms, submitting M4 audio+text correction
  flywheel feedback, or attaching the stdio MCP server.
---

# WhisperFlow Universal Agent Voice Skill

WhisperFlow is the desktop dictation companion. GPU inference lives in **whisper-cs-asr** (`xiaoli1234/whisper-cs-asr` v6.0: `v6-large-v3-pro` 32D default + `v5-turbo-fast` 4D).
Agents should talk to the running local ASR process over HTTP (or the thin stdio MCP proxy) so WhisperFlow, Kora, and coding agents all share **one** GPU VRAM footprint.

Default WhisperFlow managed URL: `http://127.0.0.1:18000`  
(Standalone `whisper-cs-asr` / Kora default often uses `http://127.0.0.1:8000` via `ASR_SERVER_URL`.)

## Health & Telemetry — `GET /health`

```bash
curl -s http://127.0.0.1:18000/health
```

`200` returns active `model`, `model_path`, `device`, `compute_type`, `vram_mb`, `cold_start_sec`, and `speaker_encoder`. `503` means weights are still loading (retry shortly).

## In-Place Model Hot-Switch — `POST /v1/models/switch`

Switch between `v6-large-v3-pro` and `v5-turbo-fast` safely under the server's single-GPU lock (old weights are freed before loading the next model to avoid double VRAM spikes):

```bash
curl -s -X POST http://127.0.0.1:18000/v1/models/switch \
  -H "Content-Type: application/json" \
  -d '{"model_path":"D:\\hf_cache\\exported\\v6\\exp13_v6_large_v3_grpo\\ct2_int8_fp16","model_name":"v6-large-v3-pro"}'
```

## Transcribe — `POST /v1/audio/transcriptions`

OpenAI-compatible multipart form. WhisperFlow sends `file`, budgeted `prompt` (`<= 220` tokens), `hotwords`, `language`, `denoise`, `glossary_postprocess`, and optional `speaker_profile`.

```bash
curl -s http://127.0.0.1:18000/v1/audio/transcriptions \
  -F file=@note.wav \
  -F prompt="Multi-UAV, MEC, MAPPO, Knowledge Graph" \
  -F hotwords="Multi-UAV MEC MAPPO" \
  -F language=zh \
  -F denoise=spectral \
  -F glossary_postprocess=true \
  -F speaker_profile=owner \
  -F response_format=json
```

| Field | Notes |
| --- | --- |
| `file` | wav / mp3 / m4a / flac / … |
| `prompt` | Comma-separated glossary/context, kept strictly `<= 220` tokens |
| `hotwords` | Space-separated priority terms for dual-channel decoder bias |
| `language` | `zh` (default for ZH-EN code-switching), `en`, or `auto` |
| `denoise` | `spectral` \| `none` \| `deepfilter` (always applied before CAM++ speaker gate) |
| `glossary_postprocess` | `true` (default Step A zero-hallucination spelling repair) \| `false` (raw decode) |
| `speaker_profile` | Enrolled profile name; empty disables speaker gate |
| `response_format` | `json` (default), `verbose_json`, `text` |

## Kora Glossary & Shared Instance

- Pull domain glossary: `GET http://127.0.0.1:7788/v1/glossary` (silent fallback if Kora is offline).
- Sync shared ASR endpoint to Kora (zero duplicate VRAM):
  ```bash
  curl -s -X PUT http://127.0.0.1:7788/v1/asr/config \
    -H "Content-Type: application/json" \
    -d '{"asr_server_url":"http://127.0.0.1:18000"}'
  ```

## M4 Correction Flywheel — `POST /v1/feedback`

Submit text-only or multipart audio+text corrections (multipart with `audio` enables future local Personal LoRA fine-tuning):

```bash
curl -s -X POST http://127.0.0.1:18000/v1/feedback \
  -F asr_raw="多步 agent 调用" \
  -F user_corrected="多步 Agent 调用" \
  -F audio=@clip.wav
```

Fetch personal M4 hotwords:

```bash
curl -s "http://127.0.0.1:18000/v1/feedback/hotwords?limit=50"
```

## stdio MCP Server

```bash
uv run python -m whisper_cs_asr.mcp_server --server-url http://127.0.0.1:18000
```

| Tool | Upstream |
| --- | --- |
| `asr_health` | `GET /health` |
| `asr_transcribe_file` | `POST /v1/audio/transcriptions` |
| `asr_list_speakers` | `GET /v1/speakers` |
| `asr_enroll_speaker` | `POST /v1/speakers/enroll` |
| `asr_submit_feedback` | `POST /v1/feedback` |
| `asr_get_hotwords` | `GET /v1/feedback/hotwords` |
