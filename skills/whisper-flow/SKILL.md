---
name: whisper-flow
description: >-
  Call the local WhisperFlow / whisper-cs-asr voice stack from any agent
  (Cursor, Claude Code, Antigravity). Use when transcribing Chinese-English
  audio, injecting Kora domain glossary terms, submitting M4 correction
  flywheel feedback, or attaching the stdio MCP server.
---

# WhisperFlow Universal Agent Voice Skill

WhisperFlow is the desktop dictation shell. GPU inference stays in **whisper-cs-asr**.
Agents should talk to the ASR process over HTTP (or the thin stdio MCP proxy). Do not
import `torch` or load weights inside the agent process.

Default WhisperFlow managed URL: `http://127.0.0.1:18000`  
(Standalone whisper-cs-asr often uses `http://127.0.0.1:8000` via `ASR_SERVER_URL`.)

## Health

```bash
curl -s http://127.0.0.1:18000/health
```

`200` means the model is loaded. `503` means the process is up and weights are still loading. Retry.

## Transcribe — `POST /v1/audio/transcriptions`

OpenAI-compatible multipart form. WhisperFlow sends `file`, `prompt`, `denoise`, and optional `speaker_profile`.

```bash
curl -s http://127.0.0.1:18000/v1/audio/transcriptions \
  -F file=@note.wav \
  -F prompt="Multi-UAV, MEC, MAPPO, 凸优化" \
  -F denoise=spectral \
  -F speaker_profile=owner \
  -F language=zh \
  -F response_format=json
```

Useful fields:

| Field | Notes |
| --- | --- |
| `file` | wav / mp3 / m4a / flac / … |
| `prompt` | Glossary + optional instruction. WhisperFlow concatenates Kora terms and `custom_prompt`. |
| `denoise` | `none` \| `spectral` \| `deepfilter` |
| `speaker_profile` | Enrolled name; empty disables the speaker gate |
| `language` | `zh` default; `auto` lets the server detect |
| `hotwords` | Extra decoder hotwords |
| `response_format` | `json` (default), `verbose_json`, `text` |

JSON body includes `text` and often `latency_ms`.

## Kora glossary injection

WhisperFlow fetches `GET {kora_server_url}/v1/glossary` (default `http://127.0.0.1:7788/v1/glossary`) when `kora_glossary_enabled` is on, then merges:

```
{glossary terms}
{custom_prompt}
```

Agents can do the same:

```bash
GLOSSARY=$(curl -s http://127.0.0.1:7788/v1/glossary)
# Accepts JSON `{ "domain_glossary": ["MAPPO", "MEC", "Multi-UAV"] }` or a CSV string.

curl -s http://127.0.0.1:18000/v1/audio/transcriptions \
  -F file=@uav-note.wav \
  -F prompt="$GLOSSARY
Keep English acronyms intact." \
  -F denoise=spectral
```

Keep the prompt under ~1000 characters. Deduplicate terms (`Multi-UAV`, `MEC`, `MAPPO`, `凸优化`).

## Correction flywheel — `POST /v1/feedback`

WhisperFlow's **纠错回流 M4** button calls this with `{ "asr_raw", "user_corrected" }`.

```bash
curl -s http://127.0.0.1:18000/v1/feedback \
  -H "Content-Type: application/json" \
  -d '{"asr_raw":"多无人机协同","user_corrected":"Multi-UAV 协同 MAPPO"}'
```

Optional JSON fields: `speaker_profile`, `domain`, `prompt_used`. Multipart with an `audio` clip is preferred when you will train Personal LoRA later.

Read live terms:

```bash
curl -s "http://127.0.0.1:18000/v1/feedback/hotwords?limit=50"
```

## Streaming — WebSocket `/v1/audio/stream`

```text
ws://127.0.0.1:18000/v1/audio/stream?language=zh&prompt=MAPPO,MEC&denoise=spectral&speaker_profile=owner
```

Send 16 kHz PCM16 frames. The server emits LocalAgreement-2 partials. Close the socket to finish.

## stdio MCP server

From the `whisper-cs-asr` repo (no GPU in this process):

```bash
uv run python -m whisper_cs_asr.mcp_server --server-url http://127.0.0.1:18000
```

Cursor / Claude Code / Antigravity `mcp.json`:

```json
{
  "mcpServers": {
    "whisper-cs-asr": {
      "command": "uv",
      "args": ["run", "python", "-m", "whisper_cs_asr.mcp_server"],
      "env": {
        "ASR_SERVER_URL": "http://127.0.0.1:18000"
      }
    }
  }
}
```

| Tool | Upstream |
| --- | --- |
| `asr_health` | `GET /health` |
| `asr_transcribe_file` | `POST /v1/audio/transcriptions` |
| `asr_list_speakers` | `GET /v1/speakers` |
| `asr_enroll_speaker` | `POST /v1/speakers/enroll` |
| `asr_submit_feedback` | `POST /v1/feedback` |
| `asr_get_hotwords` | `GET /v1/feedback/hotwords` |

`asr_transcribe_file` arguments: `audio_path` (required), `prompt`, `language`, `speaker_profile`, `denoise`, `use_feedback_hotwords`.

When `use_feedback_hotwords` is true, the MCP client appends live M4 terms to `prompt`. Combine that with a Kora glossary string for domain-accurate code-switching.

## Agent playbook

1. `asr_health` (or `GET /health`) until `200`.
2. Pull Kora terms from `http://127.0.0.1:7788/v1/glossary`.
3. Transcribe with those terms in `prompt`, `denoise=spectral`, and the user's `speaker_profile` when enrolled.
4. If the user edits the transcript, `asr_submit_feedback` immediately (`asr_raw` → `user_corrected`).
5. Prefer WhisperFlow's global hotkey (`Alt+Space` by default) when the human is dictating into another app; use this HTTP/MCP path when the agent has a file.
