#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use whisper_flow_lib::config::AppSettings;
use whisper_flow_lib::context::{AppContextKind, ForegroundContext};
use whisper_flow_lib::engine::{
    check_asr_health, delete_speaker, enroll_speaker_wav, fetch_feedback_hotwords,
    fetch_kora_glossary, format_empty_transcript, format_feedback_error, format_kora_offline,
    format_speaker_delete_error, format_speaker_enroll_error, format_speaker_list_error,
    format_speaker_missing_error, format_switch_error, format_transcribe_busy_error,
    format_transcribe_connect_error, format_transcribe_loading_error,
    format_transcribe_server_error, list_speakers, send_feedback, switch_model_in_place,
    sync_kora_asr_url, transcribe_wav, SwitchOutcome,
};

const PROXY_CHILD_ENV: &str = "WF_PROXY_ISOLATION_CHILD";
const FAKE_WAV: &[u8] = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00";

const HEALTH_200: &str = include_str!("fixtures/whisper_cs_asr/health_200_loaded.json");
const HEALTH_503: &str = include_str!("fixtures/whisper_cs_asr/health_503_loading.json");
const HEALTH_MALFORMED: &str = include_str!("fixtures/whisper_cs_asr/health_200_malformed.txt");
const SWITCH_200: &str = include_str!("fixtures/whisper_cs_asr/models_switch_200_ok.json");
const SWITCH_400: &str = include_str!("fixtures/whisper_cs_asr/models_switch_400_invalid.json");
const SWITCH_404: &str = include_str!("fixtures/whisper_cs_asr/models_switch_404_not_found.json");
const SWITCH_405: &str =
    include_str!("fixtures/whisper_cs_asr/models_switch_405_method_not_allowed.json");
const SWITCH_501: &str = include_str!("fixtures/whisper_cs_asr/models_switch_501_unsupported.json");
const ERROR_429: &str = include_str!("fixtures/whisper_cs_asr/error_429_busy.json");
const ERROR_500: &str = include_str!("fixtures/whisper_cs_asr/error_500_internal.json");
const TRANSCRIBE_200: &str = include_str!("fixtures/whisper_cs_asr/transcriptions_200_ok.json");
const TRANSCRIBE_EMPTY: &str =
    include_str!("fixtures/whisper_cs_asr/transcriptions_200_empty.json");
const TRANSCRIBE_503: &str = include_str!("fixtures/whisper_cs_asr/transcriptions_503_loading.json");
const FEEDBACK_200_AUDIO: &str =
    include_str!("fixtures/whisper_cs_asr/feedback_200_with_audio.json");
const FEEDBACK_200_TEXT: &str = include_str!("fixtures/whisper_cs_asr/feedback_200_text_only.json");
const FEEDBACK_400: &str = include_str!("fixtures/whisper_cs_asr/feedback_400_invalid.json");
const HOTWORDS_200: &str = include_str!("fixtures/whisper_cs_asr/feedback_hotwords_200_ok.json");
const SPEAKERS_200: &str = include_str!("fixtures/whisper_cs_asr/speakers_200_list.json");
const SPEAKER_ENROLL_200: &str =
    include_str!("fixtures/whisper_cs_asr/speakers_enroll_200_ok.json");
const SPEAKER_ENROLL_400: &str =
    include_str!("fixtures/whisper_cs_asr/speakers_enroll_400_invalid.json");
const SPEAKER_DELETE_200: &str =
    include_str!("fixtures/whisper_cs_asr/speakers_delete_200_ok.json");
const SPEAKER_DELETE_404: &str =
    include_str!("fixtures/whisper_cs_asr/speakers_delete_404_missing.json");

const KORA_GLOSSARY_200: &str = include_str!("fixtures/kora/glossary_200_ok.json");
const KORA_GLOSSARY_EMPTY: &str = include_str!("fixtures/kora/glossary_200_empty.json");
const KORA_ASR_CONFIG_200: &str = include_str!("fixtures/kora/asr_config_200_ok.json");
const KORA_ASR_CONFIG_500: &str = include_str!("fixtures/kora/asr_config_500_error.json");

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl RecordedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn json_body(&self) -> Value {
        serde_json::from_slice(&self.body).expect("request body should be valid JSON")
    }

    fn multipart_parts(&self) -> Vec<MultipartPart> {
        let content_type = self
            .header("content-type")
            .expect("missing Content-Type header");
        let boundary = content_type
            .split(';')
            .map(str::trim)
            .find_map(|segment| segment.strip_prefix("boundary="))
            .map(|value| value.trim_matches('"'))
            .expect("missing multipart boundary");
        parse_multipart(&self.body, boundary)
    }
}

#[derive(Debug, Clone)]
struct MultipartPart {
    name: String,
    filename: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

impl MultipartPart {
    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("multipart field should be UTF-8")
    }
}

#[derive(Debug, Clone)]
struct MockResponse {
    status: u16,
    content_type: &'static str,
    body: String,
}

impl MockResponse {
    fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            content_type: "application/json",
            body: body.to_string(),
        }
    }

    fn text(status: u16, body: &str) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: body.to_string(),
        }
    }
}

struct ReplayServer {
    url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    task: JoinHandle<()>,
}

impl ReplayServer {
    async fn start<F>(handler: F) -> Self
    where
        F: Fn(&RecordedRequest) -> MockResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback replay server");
        let addr = listener.local_addr().expect("replay server local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let handler = Arc::new(handler);

        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let recorded = Arc::clone(&recorded);
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let _ = serve_connection(stream, recorded, handler).await;
                });
            }
        });

        Self {
            url: format!("http://{addr}"),
            requests,
            task,
        }
    }

    fn recorded(&self) -> Vec<RecordedRequest> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Drop for ReplayServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve_connection<F>(
    mut stream: TcpStream,
    recorded: Arc<Mutex<Vec<RecordedRequest>>>,
    handler: Arc<F>,
) -> std::io::Result<()>
where
    F: Fn(&RecordedRequest) -> MockResponse + Send + Sync + 'static,
{
    let req = read_http_request(&mut stream).await?;
    recorded
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(req.clone());
    let resp = handler(&req);
    let reason = status_reason(resp.status);
    let bytes = resp.body.as_bytes();
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp.status,
        resp.content_type,
        bytes.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(bytes).await?;
    stream.flush().await?;
    let _ = stream.shutdown().await;
    Ok(())
}

async fn read_http_request(stream: &mut TcpStream) -> std::io::Result<RecordedRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "EOF before HTTP headers completed",
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let mut body = buf[header_end + 4..].to_vec();
    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    if is_chunked {
        loop {
            if let Some(decoded) = try_decode_chunked(&body) {
                body = decoded;
                break;
            }
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
    } else if let Some(len) = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
    {
        while body.len() < len {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(len);
    }

    Ok(RecordedRequest {
        method,
        target,
        headers,
        body,
    })
}

fn try_decode_chunked(raw: &[u8]) -> Option<Vec<u8>> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    loop {
        let rel_end = find_bytes(&raw[pos..], b"\r\n")?;
        let size_line = std::str::from_utf8(&raw[pos..pos + rel_end]).ok()?;
        let size_hex = size_line.split(';').next()?.trim();
        let size = usize::from_str_radix(size_hex, 16).ok()?;
        pos += rel_end + 2;
        if size == 0 {
            return (find_bytes(&raw[pos..], b"\r\n").is_some()).then_some(out);
        }
        if raw.len() < pos + size + 2 {
            return None;
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size + 2;
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

fn parse_multipart(body: &[u8], boundary: &str) -> Vec<MultipartPart> {
    let delimiter = format!("--{boundary}");
    let delimiter_bytes = delimiter.as_bytes();
    let mut positions = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = find_bytes(&body[search..], delimiter_bytes) {
        positions.push(search + rel);
        search += rel + delimiter_bytes.len();
    }

    let mut parts = Vec::new();
    for pair in positions.windows(2) {
        let start = pair[0] + delimiter_bytes.len();
        let end = pair[1];
        if start >= end {
            continue;
        }
        let mut slice = &body[start..end];
        if slice.starts_with(b"\r\n") {
            slice = &slice[2..];
        } else if slice.starts_with(b"--") {
            continue;
        }
        if let Some(stripped) = slice.strip_suffix(b"\r\n") {
            slice = stripped;
        }
        let Some(header_end) = find_bytes(slice, b"\r\n\r\n") else {
            continue;
        };
        let header_text = String::from_utf8_lossy(&slice[..header_end]);
        let content = slice[header_end + 4..].to_vec();
        let mut name = String::new();
        let mut filename = None;
        let mut content_type = None;
        for line in header_text.split("\r\n") {
            if let Some((key, value)) = line.split_once(':') {
                let key = key.trim().to_ascii_lowercase();
                let value = value.trim();
                if key == "content-disposition" {
                    name = extract_header_param(value, "name").unwrap_or_default();
                    filename = extract_header_param(value, "filename");
                } else if key == "content-type" {
                    content_type = Some(value.to_string());
                }
            }
        }
        parts.push(MultipartPart {
            name,
            filename,
            content_type,
            body: content,
        });
    }
    parts
}

fn extract_header_param(header: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    header.split(';').map(str::trim).find_map(|segment| {
        segment
            .strip_prefix(&prefix)
            .map(|value| value.trim_matches('"').to_string())
    })
}

fn part_map(parts: &[MultipartPart]) -> HashMap<&str, &MultipartPart> {
    parts.iter().map(|part| (part.name.as_str(), part)).collect()
}

async fn closed_loopback_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("ephemeral addr");
    drop(listener);
    format!("http://{addr}")
}

fn external_settings(asr_url: &str, kora_url: &str, locale: &str) -> AppSettings {
    AppSettings {
        asr_mode: "external".into(),
        asr_server_url: asr_url.to_string(),
        kora_server_url: kora_url.to_string(),
        locale: locale.to_string(),
        ..AppSettings::default()
    }
}

fn assert_friendly_error(err: &str) {
    let lower = err.to_ascii_lowercase();
    for forbidden in [
        "error sending request",
        "tcp connect",
        "connection refused",
        "os error",
        "reqwest",
        "http://127.0.0.1:",
        "stack backtrace",
        "panicked at",
    ] {
        assert!(
            !lower.contains(forbidden),
            "raw technical leak `{forbidden}` in user-facing error: {err}"
        );
    }
}

#[tokio::test]
async fn health_contract_covers_loaded_loading_malformed_and_unreachable() {
    let loaded = ReplayServer::start(|_| MockResponse::json(200, HEALTH_200)).await;
    let status = check_asr_health(&loaded.url).await;
    assert!(status.ok);
    assert_eq!(status.status, 200);
    assert_eq!(status.model.as_deref(), Some("v6-large-v3-pro"));
    assert_eq!(
        status.model_path.as_deref(),
        Some(r"D:\hf_cache\exported\v6\v6-large-v3-pro\ct2_int8_fp16")
    );
    assert_eq!(status.device.as_deref(), Some("cuda"));
    assert_eq!(status.compute_type.as_deref(), Some("int8_float16"));
    assert_eq!(status.vram_mb, Some(2040.5));
    assert_eq!(status.cold_start_sec, Some(1.42));
    assert_eq!(status.speaker_encoder.as_deref(), Some("cam++"));
    assert!(status.error.is_none());
    let req = &loaded.recorded()[0];
    assert_eq!(req.method, "GET");
    assert_eq!(req.target, "/health");

    let loading = ReplayServer::start(|_| MockResponse::json(503, HEALTH_503)).await;
    let status = check_asr_health(&loading.url).await;
    assert!(!status.ok);
    assert_eq!(status.status, 503);
    assert_eq!(status.model.as_deref(), Some("v6-large-v3-pro"));
    assert_eq!(status.cold_start_sec, None);

    let malformed = ReplayServer::start(|_| MockResponse::text(200, HEALTH_MALFORMED)).await;
    let status = check_asr_health(&malformed.url).await;
    assert!(status.ok);
    assert_eq!(status.status, 200);
    assert!(status.model.is_none());
    assert!(status.vram_mb.is_none());

    let dropped = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind drop-on-accept listener");
    let dropped_url = format!("http://{}", dropped.local_addr().expect("dropped addr"));
    let drop_task = tokio::spawn(async move {
        if let Ok((stream, _)) = dropped.accept().await {
            drop(stream);
        }
    });
    let status = check_asr_health(&dropped_url).await;
    drop_task.abort();
    assert!(!status.ok);
    assert_eq!(status.status, 0);
    assert_eq!(status.error.as_deref(), Some("unreachable"));

    let down_url = closed_loopback_url().await;
    let status = check_asr_health(&down_url).await;
    assert!(!status.ok);
    assert_eq!(status.status, 0);
    assert!(
        matches!(status.error.as_deref(), Some("unreachable" | "timeout")),
        "unexpected health down error label: {:?}",
        status.error
    );
}

#[tokio::test]
async fn switch_model_contract_covers_payload_legacy_fallbacks_and_errors() {
    let ok_server = ReplayServer::start(|_| MockResponse::json(200, SWITCH_200)).await;
    let outcome = switch_model_in_place(
        &ok_server.url,
        r"D:\hf_cache\exported\v5\v5-turbo-fast\ct2_int8_fp16",
        Some("v5-turbo-fast"),
        "zh-CN",
    )
    .await
    .expect("switch should succeed");
    let SwitchOutcome::Switched(health) = outcome else {
        panic!("expected SwitchOutcome::Switched");
    };
    assert!(health.ok);
    assert_eq!(health.model.as_deref(), Some("v5-turbo-fast"));
    assert_eq!(health.vram_mb, Some(1180.25));

    let without_name = switch_model_in_place(
        &ok_server.url,
        r"D:\hf_cache\exported\v5\v5-turbo-fast\ct2_int8_fp16",
        Some("   "),
        "en",
    )
    .await
    .expect("switch without model_name should succeed");
    assert!(matches!(without_name, SwitchOutcome::Switched(_)));

    let recorded = ok_server.recorded();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[0].method, "POST");
    assert_eq!(recorded[0].target, "/v1/models/switch");
    let first_body = recorded[0].json_body();
    assert_eq!(
        first_body.get("model_path").and_then(Value::as_str),
        Some(r"D:\hf_cache\exported\v5\v5-turbo-fast\ct2_int8_fp16")
    );
    assert_eq!(
        first_body.get("model_name").and_then(Value::as_str),
        Some("v5-turbo-fast")
    );
    let second_body = recorded[1].json_body();
    assert!(second_body.get("model_name").is_none());

    for (code, fixture) in [
        (404, SWITCH_404),
        (405, SWITCH_405),
        (501, SWITCH_501),
    ] {
        let server = ReplayServer::start(move |_| MockResponse::json(code, fixture)).await;
        let outcome = switch_model_in_place(&server.url, r"D:\models\v5", None, "en")
            .await
            .expect("legacy status should map to Unsupported");
        assert_eq!(outcome, SwitchOutcome::Unsupported);
    }

    for (code, fixture) in [(400, SWITCH_400), (429, ERROR_429), (500, ERROR_500)] {
        let server = ReplayServer::start(move |_| MockResponse::json(code, fixture)).await;
        for locale in ["zh-CN", "en"] {
            let err = switch_model_in_place(&server.url, r"D:\models\broken", None, locale)
                .await
                .expect_err("error status should return Err");
            assert_eq!(err, format_switch_error(code, locale));
            assert_friendly_error(&err);
        }
    }

    let down_url = closed_loopback_url().await;
    for locale in ["zh-CN", "en"] {
        let err = switch_model_in_place(&down_url, r"D:\models\v5", None, locale)
            .await
            .expect_err("offline server should return Err");
        assert_eq!(err, format_transcribe_connect_error(locale, &down_url));
        assert_friendly_error(&err);
    }
}

#[tokio::test]
async fn transcribe_contract_injects_context_in_tech_and_skips_in_chat() {
    let kora = ReplayServer::start(|req| match req.target.as_str() {
        "/v1/glossary" => MockResponse::json(200, KORA_GLOSSARY_200),
        _ => MockResponse::json(404, SWITCH_404),
    })
    .await;
    let asr = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("GET", "/v1/feedback/hotwords?limit=50") => MockResponse::json(200, HOTWORDS_200),
        ("POST", "/v1/audio/transcriptions") => MockResponse::json(200, TRANSCRIBE_200),
        _ => MockResponse::json(404, SWITCH_404),
    })
    .await;

    let mut tech_settings = external_settings(&asr.url, &kora.url, "zh-CN");
    tech_settings.custom_prompt = "CustomTerm, MAPPO".into();
    tech_settings.denoise = "spectral".into();
    tech_settings.glossary_postprocess = true;
    tech_settings.language = "zh".into();
    tech_settings.speaker_profile = "张三".into();
    tech_settings.app_aware_context = true;
    tech_settings.kora_glossary_enabled = true;
    tech_settings.feedback_hotwords_enabled = true;

    let tech_fg = ForegroundContext {
        app_name: "Cursor".into(),
        window_title: "whisper-flow".into(),
        kind: AppContextKind::Tech,
    };
    let transcript = transcribe_wav(FAKE_WAV.to_vec(), &tech_settings, &tech_fg)
        .await
        .expect("tech transcription should succeed");
    assert_eq!(transcript.text, "我们用凸优化解决多智能体 MAPPO 调度问题。");
    assert_eq!(transcript.latency_ms, 412);
    assert_eq!(transcript.model, "v6-large-v3-pro");

    assert_eq!(kora.recorded().len(), 1);
    assert_eq!(kora.recorded()[0].target, "/v1/glossary");

    let asr_reqs = asr.recorded();
    assert_eq!(asr_reqs.len(), 2);
    assert_eq!(asr_reqs[0].target, "/v1/feedback/hotwords?limit=50");
    assert_eq!(asr_reqs[1].method, "POST");
    assert_eq!(asr_reqs[1].target, "/v1/audio/transcriptions");

    let parts = asr_reqs[1].multipart_parts();
    let fields = part_map(&parts);
    let file = fields.get("file").expect("missing file part");
    assert_eq!(file.filename.as_deref(), Some("audio.wav"));
    assert_eq!(file.content_type.as_deref(), Some("audio/wav"));
    assert_eq!(file.body, FAKE_WAV);
    assert_eq!(fields["denoise"].text(), "spectral");
    assert_eq!(fields["glossary_postprocess"].text(), "true");
    assert_eq!(fields["language"].text(), "zh");
    assert_eq!(fields["speaker_profile"].text(), "张三");

    let prompt = fields["prompt"].text();
    for term in ["CustomTerm", "MAPPO", "MEC", "Multi-UAV", "凸优化", "GRPO"] {
        assert!(prompt.contains(term), "missing `{term}` in prompt: {prompt}");
    }
    let mappo_count = prompt
        .split(',')
        .filter(|term| term.trim().eq_ignore_ascii_case("mappo"))
        .count();
    assert_eq!(mappo_count, 1, "expected deduped MAPPO in prompt: {prompt}");

    let hotwords = fields["hotwords"].text();
    for term in ["CustomTerm", "MAPPO", "MEC", "Multi-UAV", "凸优化", "GRPO"] {
        assert!(
            hotwords.contains(term),
            "missing `{term}` in hotwords: {hotwords}"
        );
    }

    // Chat context with app_aware_context enabled must skip Kora & feedback hotwords
    let chat_kora = ReplayServer::start(|_| MockResponse::json(200, KORA_GLOSSARY_200)).await;
    let chat_asr = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("POST", "/v1/audio/transcriptions") => MockResponse::json(200, TRANSCRIBE_200),
        _ => MockResponse::json(500, ERROR_500),
    })
    .await;
    let mut chat_settings = external_settings(&chat_asr.url, &chat_kora.url, "en");
    chat_settings.custom_prompt = "CustomTerm".into();
    chat_settings.app_aware_context = true;
    chat_settings.glossary_postprocess = false;
    chat_settings.language = "auto".into();
    chat_settings.speaker_profile = "  ".into();
    let chat_fg = ForegroundContext {
        app_name: "WeChat".into(),
        window_title: "文件传输助手".into(),
        kind: AppContextKind::Chat,
    };
    transcribe_wav(FAKE_WAV.to_vec(), &chat_settings, &chat_fg)
        .await
        .expect("chat transcription should succeed");
    assert!(chat_kora.recorded().is_empty());
    assert_eq!(chat_asr.recorded().len(), 1);
    let chat_parts = chat_asr.recorded()[0].multipart_parts();
    let chat_fields = part_map(&chat_parts);
    assert_eq!(chat_fields["prompt"].text(), "");
    assert_eq!(chat_fields["glossary_postprocess"].text(), "false");
    assert!(!chat_fields.contains_key("hotwords"));
    assert!(!chat_fields.contains_key("language"));
    assert!(!chat_fields.contains_key("speaker_profile"));
}

#[tokio::test]
async fn transcribe_contract_handles_silent_degradation_empty_and_errors() {
    let dead_kora = closed_loopback_url().await;
    let degraded_asr = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("GET", "/v1/feedback/hotwords?limit=50") => MockResponse::json(500, ERROR_500),
        ("POST", "/v1/audio/transcriptions") => MockResponse::json(200, TRANSCRIBE_200),
        _ => MockResponse::json(404, SWITCH_404),
    })
    .await;
    let mut settings = external_settings(&degraded_asr.url, &dead_kora, "en");
    settings.custom_prompt = "OnlyCustom".into();
    let fg = ForegroundContext {
        app_name: "Cursor".into(),
        window_title: "main.rs".into(),
        kind: AppContextKind::Tech,
    };
    let ok = transcribe_wav(FAKE_WAV.to_vec(), &settings, &fg)
        .await
        .expect("offline Kora and failing hotwords must degrade silently");
    assert_eq!(ok.model, "v6-large-v3-pro");
    let parts = degraded_asr.recorded()[1].multipart_parts();
    let fields = part_map(&parts);
    assert_eq!(fields["prompt"].text(), "OnlyCustom");

    let cases = [
        (200u16, TRANSCRIBE_EMPTY, "empty"),
        (429u16, ERROR_429, "busy"),
        (503u16, TRANSCRIBE_503, "loading"),
        (500u16, ERROR_500, "server"),
    ];
    for (status, fixture, kind) in cases {
        let server = ReplayServer::start(move |req| match req.target.as_str() {
            "/v1/audio/transcriptions" => MockResponse::json(status, fixture),
            _ => MockResponse::json(500, ERROR_500),
        })
        .await;
        for locale in ["zh-CN", "en"] {
            let mut s = external_settings(&server.url, &dead_kora, locale);
            s.kora_glossary_enabled = false;
            s.feedback_hotwords_enabled = false;
            let err = transcribe_wav(FAKE_WAV.to_vec(), &s, &fg)
                .await
                .expect_err("non-2xx or empty transcript should return Err");
            let expected = match kind {
                "empty" => format_empty_transcript(locale),
                "busy" => format_transcribe_busy_error(locale),
                "loading" => format_transcribe_loading_error(locale),
                _ => format_transcribe_server_error(locale),
            };
            assert_eq!(err, expected);
            assert_friendly_error(&err);
        }
    }

    let dead_asr = closed_loopback_url().await;
    for locale in ["zh-CN", "en"] {
        let mut s = external_settings(&dead_asr, &dead_kora, locale);
        s.kora_glossary_enabled = false;
        s.feedback_hotwords_enabled = false;
        let err = transcribe_wav(FAKE_WAV.to_vec(), &s, &fg)
            .await
            .expect_err("offline ASR should return Err");
        assert_eq!(err, format_transcribe_connect_error(locale, &dead_asr));
        assert_friendly_error(&err);
    }
}

#[tokio::test]
async fn feedback_and_hotwords_contracts_cover_multipart_json_and_fallbacks() {
    let server = ReplayServer::start(|req| {
        let ct = req.header("content-type").unwrap_or_default();
        match (req.method.as_str(), req.target.as_str()) {
            ("POST", "/v1/feedback") if ct.starts_with("multipart/form-data") => {
                MockResponse::json(200, FEEDBACK_200_AUDIO)
            }
            ("POST", "/v1/feedback") => MockResponse::json(200, FEEDBACK_200_TEXT),
            ("GET", "/v1/feedback/hotwords?limit=50") => MockResponse::json(200, HOTWORDS_200),
            _ => MockResponse::json(404, SWITCH_404),
        }
    })
    .await;

    send_feedback(
        &server.url,
        "我们用突优化做MAPO",
        "我们用凸优化做MAPPO",
        Some(FAKE_WAV.to_vec()),
        "zh-CN",
    )
    .await
    .expect("multipart feedback should succeed");

    send_feedback(
        &server.url,
        "我们用突优化做MAPO",
        "我们用凸优化做MAPPO",
        None,
        "en",
    )
    .await
    .expect("JSON feedback fallback should succeed");

    let hotwords = fetch_feedback_hotwords(&server.url).await;
    assert_eq!(hotwords, vec!["凸优化", "MAPPO", "GRPO"]);

    let reqs = server.recorded();
    assert_eq!(reqs.len(), 3);

    let mp_parts = reqs[0].multipart_parts();
    let mp = part_map(&mp_parts);
    assert_eq!(mp["asr_raw"].text(), "我们用突优化做MAPO");
    assert_eq!(mp["user_corrected"].text(), "我们用凸优化做MAPPO");
    assert_eq!(mp["audio"].filename.as_deref(), Some("clip.wav"));
    assert_eq!(mp["audio"].content_type.as_deref(), Some("audio/wav"));
    assert_eq!(mp["audio"].body, FAKE_WAV);

    assert!(reqs[1]
        .header("content-type")
        .unwrap_or_default()
        .starts_with("application/json"));
    assert_eq!(
        reqs[1].json_body(),
        serde_json::json!({
            "asr_raw": "我们用突优化做MAPO",
            "user_corrected": "我们用凸优化做MAPPO"
        })
    );
    assert_eq!(reqs[2].target, "/v1/feedback/hotwords?limit=50");

    let err_server = ReplayServer::start(|req| match req.target.as_str() {
        "/v1/feedback" => MockResponse::json(400, FEEDBACK_400),
        "/v1/feedback/hotwords?limit=50" => MockResponse::json(500, ERROR_500),
        _ => MockResponse::json(404, SWITCH_404),
    })
    .await;
    for locale in ["zh-CN", "en"] {
        let err = send_feedback(&err_server.url, "", "fixed", None, locale)
            .await
            .expect_err("400 feedback should return localized Err");
        assert_eq!(err, format_feedback_error(locale));
        assert_friendly_error(&err);
    }
    assert!(fetch_feedback_hotwords(&err_server.url).await.is_empty());

    let down_url = closed_loopback_url().await;
    assert!(fetch_feedback_hotwords(&down_url).await.is_empty());
    let err = send_feedback(&down_url, "a", "b", None, "en")
        .await
        .expect_err("offline feedback should return localized Err");
    assert_eq!(err, format_feedback_error("en"));
    assert_friendly_error(&err);
}

#[tokio::test]
async fn speaker_contracts_cover_list_enroll_cjk_delete_and_errors() {
    let server = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("GET", "/v1/speakers") => MockResponse::json(200, SPEAKERS_200),
        ("POST", "/v1/speakers/enroll") => MockResponse::json(200, SPEAKER_ENROLL_200),
        ("DELETE", "/v1/speakers/%E5%BC%A0%E4%B8%89") => {
            MockResponse::json(200, SPEAKER_DELETE_200)
        }
        _ => MockResponse::json(404, SPEAKER_DELETE_404),
    })
    .await;

    let profiles = list_speakers(&server.url, "zh-CN")
        .await
        .expect("list speakers should succeed");
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0].name, "alice");
    assert_eq!(profiles[0].encoder.as_deref(), Some("cam++"));
    assert_eq!(profiles[0].num_clips, Some(2));
    assert_eq!(profiles[1].name, "张三");

    let enrolled = enroll_speaker_wav(&server.url, "张三", FAKE_WAV.to_vec(), "zh-CN")
        .await
        .expect("enroll speaker should succeed");
    assert_eq!(enrolled.name, "张三");
    assert_eq!(enrolled.encoder.as_deref(), Some("cam++"));
    assert_eq!(enrolled.num_clips, Some(1));

    delete_speaker(&server.url, "张三", "zh-CN")
        .await
        .expect("delete CJK speaker should succeed");

    let reqs = server.recorded();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].target, "/v1/speakers");
    assert_eq!(reqs[1].target, "/v1/speakers/enroll");
    let enroll_parts = reqs[1].multipart_parts();
    let enroll = part_map(&enroll_parts);
    assert_eq!(enroll["name"].text(), "张三");
    assert_eq!(enroll["file"].filename.as_deref(), Some("enroll.wav"));
    assert_eq!(enroll["file"].content_type.as_deref(), Some("audio/wav"));
    assert_eq!(enroll["file"].body, FAKE_WAV);
    assert_eq!(reqs[2].method, "DELETE");
    assert_eq!(reqs[2].target, "/v1/speakers/%E5%BC%A0%E4%B8%89");

    let missing_server =
        ReplayServer::start(|_| MockResponse::json(404, SPEAKER_DELETE_404)).await;
    for locale in ["zh-CN", "en"] {
        let err = delete_speaker(&missing_server.url, "张三", locale)
            .await
            .expect_err("404 delete should return missing speaker error");
        assert_eq!(err, format_speaker_missing_error(locale));
        assert_friendly_error(&err);
    }

    let err_server = ReplayServer::start(|req| match req.target.as_str() {
        "/v1/speakers/enroll" => MockResponse::json(400, SPEAKER_ENROLL_400),
        _ => MockResponse::json(500, ERROR_500),
    })
    .await;
    for locale in ["zh-CN", "en"] {
        let list_err = list_speakers(&err_server.url, locale)
            .await
            .expect_err("500 list should return localized error");
        assert_eq!(list_err, format_speaker_list_error(locale));
        assert_friendly_error(&list_err);

        let enroll_err = enroll_speaker_wav(&err_server.url, "张三", FAKE_WAV.to_vec(), locale)
            .await
            .expect_err("400 enroll should return localized error");
        assert_eq!(enroll_err, format_speaker_enroll_error(locale));
        assert_friendly_error(&enroll_err);

        let delete_err = delete_speaker(&err_server.url, "张三", locale)
            .await
            .expect_err("500 delete should return localized error");
        assert_eq!(delete_err, format_speaker_delete_error(locale));
        assert_friendly_error(&delete_err);
    }
}

#[tokio::test]
async fn kora_glossary_and_asr_config_contracts() {
    let kora = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("GET", "/v1/glossary") => MockResponse::json(200, KORA_GLOSSARY_200),
        ("PUT", "/v1/asr/config") => MockResponse::json(200, KORA_ASR_CONFIG_200),
        _ => MockResponse::json(404, KORA_ASR_CONFIG_500),
    })
    .await;

    let glossary = fetch_kora_glossary(&kora.url)
        .await
        .expect("Kora glossary should succeed");
    assert_eq!(glossary, "MAPPO, MEC, Multi-UAV, 凸优化");

    let synced = sync_kora_asr_url(&kora.url, "http://127.0.0.1:18000/", "zh-CN")
        .await
        .expect("Kora ASR config sync should succeed");
    assert_eq!(synced, "http://127.0.0.1:18000");

    let reqs = kora.recorded();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].target, "/v1/glossary");
    assert_eq!(reqs[1].method, "PUT");
    assert_eq!(reqs[1].target, "/v1/asr/config");
    assert_eq!(
        reqs[1].json_body(),
        serde_json::json!({ "asr_server_url": "http://127.0.0.1:18000" })
    );

    let empty_kora = ReplayServer::start(|_| MockResponse::json(200, KORA_GLOSSARY_EMPTY)).await;
    assert_eq!(fetch_kora_glossary(&empty_kora.url).await.unwrap(), "");

    let err_kora = ReplayServer::start(|_| MockResponse::json(500, KORA_ASR_CONFIG_500)).await;
    for locale in ["zh-CN", "en"] {
        let err = sync_kora_asr_url(&err_kora.url, "http://127.0.0.1:18000", locale)
            .await
            .expect_err("500 Kora sync should return localized offline error");
        assert_eq!(err, format_kora_offline(locale));
        assert_friendly_error(&err);
    }

    let down_kora = closed_loopback_url().await;
    assert!(fetch_kora_glossary(&down_kora).await.is_err());
    for locale in ["zh-CN", "en"] {
        let err = sync_kora_asr_url(&down_kora, "http://127.0.0.1:18000", locale)
            .await
            .expect_err("offline Kora sync should return localized error");
        assert_eq!(err, format_kora_offline(locale));
        assert_friendly_error(&err);
    }
}

#[tokio::test]
async fn loopback_calls_bypass_invalid_env_proxy() {
    if std::env::var(PROXY_CHILD_ENV).as_deref() != Ok("1") {
        let exe = std::env::current_exe().expect("current test executable");
        let output = Command::new(exe)
            .args([
                "--exact",
                "loopback_calls_bypass_invalid_env_proxy",
                "--nocapture",
            ])
            .env(PROXY_CHILD_ENV, "1")
            .env("HTTP_PROXY", "http://127.0.0.1:1")
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env("ALL_PROXY", "http://127.0.0.1:1")
            .env("http_proxy", "http://127.0.0.1:1")
            .env("https_proxy", "http://127.0.0.1:1")
            .env("all_proxy", "http://127.0.0.1:1")
            .env("NO_PROXY", "")
            .env("no_proxy", "")
            .output()
            .expect("spawn proxy isolation child");
        assert!(
            output.status.success(),
            "proxy isolation child failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }

    let asr = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("GET", "/health") => MockResponse::json(200, HEALTH_200),
        ("POST", "/v1/models/switch") => MockResponse::json(200, SWITCH_200),
        ("POST", "/v1/audio/transcriptions") => MockResponse::json(200, TRANSCRIBE_200),
        ("POST", "/v1/feedback") => MockResponse::json(200, FEEDBACK_200_TEXT),
        ("GET", "/v1/feedback/hotwords?limit=50") => MockResponse::json(200, HOTWORDS_200),
        ("GET", "/v1/speakers") => MockResponse::json(200, SPEAKERS_200),
        ("POST", "/v1/speakers/enroll") => MockResponse::json(200, SPEAKER_ENROLL_200),
        ("DELETE", "/v1/speakers/%E5%BC%A0%E4%B8%89") => {
            MockResponse::json(200, SPEAKER_DELETE_200)
        }
        _ => MockResponse::json(404, SWITCH_404),
    })
    .await;
    let kora = ReplayServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
        ("GET", "/v1/glossary") => MockResponse::json(200, KORA_GLOSSARY_200),
        ("PUT", "/v1/asr/config") => MockResponse::json(200, KORA_ASR_CONFIG_200),
        _ => MockResponse::json(404, KORA_ASR_CONFIG_500),
    })
    .await;

    assert!(check_asr_health(&asr.url).await.ok);
    assert!(matches!(
        switch_model_in_place(&asr.url, r"D:\models\v5", Some("v5-turbo-fast"), "en")
            .await
            .expect("switch should bypass proxy"),
        SwitchOutcome::Switched(_)
    ));
    let settings = external_settings(&asr.url, &kora.url, "en");
    let fg = ForegroundContext {
        app_name: "Cursor".into(),
        window_title: "whisper-flow".into(),
        kind: AppContextKind::Tech,
    };
    assert_eq!(
        transcribe_wav(FAKE_WAV.to_vec(), &settings, &fg)
            .await
            .expect("transcribe should bypass proxy")
            .model,
        "v6-large-v3-pro"
    );
    send_feedback(&asr.url, "a", "b", None, "en")
        .await
        .expect("feedback should bypass proxy");
    assert_eq!(fetch_feedback_hotwords(&asr.url).await.len(), 3);
    assert_eq!(
        list_speakers(&asr.url, "en")
            .await
            .expect("list_speakers should bypass proxy")
            .len(),
        2
    );
    enroll_speaker_wav(&asr.url, "张三", FAKE_WAV.to_vec(), "en")
        .await
        .expect("enroll should bypass proxy");
    delete_speaker(&asr.url, "张三", "en")
        .await
        .expect("delete should bypass proxy");
    assert!(fetch_kora_glossary(&kora.url)
        .await
        .expect("kora glossary should bypass proxy")
        .contains("MAPPO"));
    assert_eq!(
        sync_kora_asr_url(&kora.url, &asr.url, "en")
            .await
            .expect("kora config sync should bypass proxy"),
        "http://127.0.0.1:18000"
    );
}
