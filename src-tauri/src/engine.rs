use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{app_data_dir, AppSettings, DEFAULT_REPO_PATH};
use crate::context::{self, ForegroundContext};
use crate::models::{self, DiscoverResult};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LOG_LIMIT: usize = 80;
const PROXY_ENV_KEYS: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "FTP_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "ftp_proxy",
];
const EXTRA_MODEL_ROOTS: &[&str] = &[r"D:\hf_cache\exported"];

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub current_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HealthStatus {
    pub ok: bool,
    pub status: u16,
    pub model: Option<String>,
    pub model_path: Option<String>,
    pub device: Option<String>,
    pub compute_type: Option<String>,
    pub vram_mb: Option<f64>,
    pub cold_start_sec: Option<f64>,
    pub speaker_encoder: Option<String>,
    pub error: Option<String>,
}

impl HealthStatus {
    fn down(status: u16, error: Option<String>) -> Self {
        Self {
            ok: false,
            status,
            model: None,
            model_path: None,
            device: None,
            compute_type: None,
            vram_mb: None,
            cold_start_sec: None,
            speaker_encoder: None,
            error,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Transcript {
    pub text: String,
    pub latency_ms: u64,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub running: bool,
    pub managed_by_self: bool,
    pub shared_instance: bool,
    pub pid: Option<u32>,
    pub model_path: Option<String>,
    pub logs: Vec<String>,
    pub asr_mode: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SwitchOutcome {
    Switched(HealthStatus),
    Unsupported,
}

pub struct ManagedEngine {
    child: Option<Child>,
    logs: Arc<Mutex<VecDeque<String>>>,
    model_path: Option<String>,
}

impl Default for ManagedEngine {
    fn default() -> Self {
        Self {
            child: None,
            logs: Arc::new(Mutex::new(VecDeque::new())),
            model_path: None,
        }
    }
}

impl ManagedEngine {
    pub fn status(&mut self, asr_mode: &str, health_ok: bool) -> EngineStatus {
        self.reap_if_exited();
        let logs = lock(&self.logs).iter().cloned().collect();
        let managed_by_self = self.child.is_some();
        let shared_instance = !managed_by_self && health_ok;
        EngineStatus {
            running: managed_by_self || shared_instance,
            managed_by_self,
            shared_instance,
            pid: self.child.as_ref().map(Child::id),
            model_path: self.model_path.clone(),
            logs,
            asr_mode: asr_mode.to_string(),
        }
    }

    pub fn start(&mut self, settings: &AppSettings) -> Result<EngineStatus, String> {
        self.stop(&settings.asr_mode, false);
        if settings.asr_mode != "managed" {
            self.model_path = Some(settings.model_path.clone());
            return Ok(self.status(&settings.asr_mode, false));
        }
        let repo = PathBuf::from(&settings.repo_path);
        if !repo.is_dir() {
            return Err(format!("voice engine repo not found: {}", settings.repo_path));
        }
        let plan = resolve_launch_plan(&repo, &settings.model_path, settings.port)?;
        let mut child = spawn_engine(&plan)?;
        attach_log_pump(&mut child, Arc::clone(&self.logs));
        self.model_path = Some(settings.model_path.clone());
        self.child = Some(child);
        Ok(self.status(&settings.asr_mode, false))
    }

    pub fn take_child(&mut self) -> Option<Child> {
        self.child.take()
    }

    pub fn set_model_path(&mut self, model_path: impl Into<String>) {
        self.model_path = Some(model_path.into());
    }

    pub fn stop(&mut self, asr_mode: &str, health_ok: bool) -> EngineStatus {
        if let Some(child) = self.child.take() {
            shutdown_child(child);
        }
        self.status(asr_mode, health_ok)
    }

    fn reap_if_exited(&mut self) {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    self.child = None;
                }
                Ok(None) => {}
            }
        }
    }
}

impl Drop for ManagedEngine {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            shutdown_child(child);
        }
    }
}

pub fn shutdown_child(mut child: Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let pid = child.id();
        let mut killer = Command::new("taskkill");
        killer
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = killer.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn strip_windows_prefix(path: &str) -> String {
    path.trim()
        .strip_prefix(r"\\?\")
        .unwrap_or(path.trim())
        .to_string()
}

pub fn discover_models() -> DiscoverResult {
    let gpu = models::probe_gpu_info();
    let extra: Vec<PathBuf> = EXTRA_MODEL_ROOTS.iter().map(PathBuf::from).collect();
    models::discover_local_models(
        &app_data_dir().join("models"),
        &extra,
        DEFAULT_REPO_PATH,
        &gpu.recommended_model_id,
    )
}

pub fn history_model_label(model_path: &str) -> String {
    let trimmed = strip_windows_prefix(model_path);
    if trimmed.is_empty() {
        return String::new();
    }
    model_dir_display_name(Path::new(&trimmed), &trimmed)
}

pub fn model_dir_display_name(dir: &Path, fallback: &str) -> String {
    let basename = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| fallback.to_string());
    if is_ct2_export_dirname(&basename) {
        dir.parent()
            .and_then(|parent| parent.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or(basename)
    } else {
        basename
    }
}

fn is_ct2_export_dirname(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "ct2_int8_fp16" || lower.starts_with("ct2_")
}

pub fn is_english_locale(locale: &str) -> bool {
    locale.to_ascii_lowercase().starts_with("en")
}

pub fn should_start_managed_engine(settings: &AppSettings, health_ok: bool) -> bool {
    !health_ok
        && settings.asr_mode == "managed"
        && settings.auto_start_engine
        && !settings.model_path.trim().is_empty()
        && Path::new(&settings.repo_path).is_dir()
}

fn asr_host_label(asr_url: &str) -> String {
    let trimmed = asr_url.trim().trim_end_matches('/');
    let host = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    if host.is_empty() {
        "127.0.0.1:18000".into()
    } else {
        host.to_string()
    }
}

pub fn format_transcribe_connect_error(locale: &str, asr_url: &str) -> String {
    if is_english_locale(locale) {
        "Local voice engine unreachable".into()
    } else {
        format!(
            "无法连接本地语音引擎 ({})，请点击「启动引擎」或在语音引擎页检查模型路径",
            asr_host_label(asr_url)
        )
    }
}

pub fn format_transcribe_timeout_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Transcription timed out".into()
    } else {
        "语音转写超时，请稍后重试".into()
    }
}

pub fn format_transcribe_busy_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Voice engine busy (429)".into()
    } else {
        "语音引擎繁忙，请稍候再试".into()
    }
}

pub fn format_transcribe_loading_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Voice engine is still loading, please retry".into()
    } else {
        "语音引擎正在加载模型，请稍候再试".into()
    }
}

pub fn format_transcribe_server_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Voice engine error, check logs".into()
    } else {
        "语音引擎内部错误，请查看引擎日志".into()
    }
}

pub fn format_empty_transcript(locale: &str) -> String {
    if is_english_locale(locale) {
        "No speech detected".into()
    } else {
        "未识别到有效语音，请靠近麦克风后重试".into()
    }
}

pub fn format_engine_start_error(error: &str, locale: &str) -> String {
    if is_english_locale(locale) {
        format!("Could not start the local voice engine: {error}")
    } else {
        format!("无法启动本地语音引擎：{error}")
    }
}

pub fn format_engine_wake_timeout(locale: &str) -> String {
    if is_english_locale(locale) {
        "Voice engine start timed out, check engine logs".into()
    } else {
        "语音引擎启动超时，请查看引擎日志".into()
    }
}

pub fn format_kora_offline(locale: &str) -> String {
    if is_english_locale(locale) {
        "Kora is offline, start the knowledge base and retry".into()
    } else {
        "无法连接 Kora，请确认知识库服务已启动".into()
    }
}

pub fn format_paste_fallback(locale: &str) -> String {
    if is_english_locale(locale) {
        "Copied, press Ctrl+V".into()
    } else {
        "已复制到剪贴板，请按 Ctrl+V 粘贴".into()
    }
}

pub fn format_switch_error(status: u16, locale: &str) -> String {
    match status {
        400 => {
            if is_english_locale(locale) {
                "Could not switch models: invalid model path".into()
            } else {
                "无法切换模型：模型路径无效".into()
            }
        }
        429 => format_transcribe_busy_error(locale),
        500 => {
            if is_english_locale(locale) {
                "Model switch failed, check engine logs".into()
            } else {
                "模型切换失败，请查看引擎日志".into()
            }
        }
        _ => {
            if is_english_locale(locale) {
                format!("Model switch failed ({status})")
            } else {
                format!("模型切换失败 ({status})")
            }
        }
    }
}

pub fn format_feedback_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not submit correction feedback".into()
    } else {
        "纠错回流提交失败，请稍后重试".into()
    }
}

pub fn format_speaker_list_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not load speaker profiles".into()
    } else {
        "无法读取说话人档案列表，请确认语音引擎已启动".into()
    }
}

pub fn format_speaker_enroll_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not enroll the speaker profile".into()
    } else {
        "声纹录入失败，请靠近麦克风后重试".into()
    }
}

pub fn format_speaker_delete_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Could not delete the speaker profile".into()
    } else {
        "删除说话人档案失败，请稍后重试".into()
    }
}

pub fn format_speaker_name_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Speaker name is invalid. Use letters, digits, CJK characters, _ or -.".into()
    } else {
        "说话人名称无效，请使用汉字、字母、数字、下划线或短横线".into()
    }
}

pub fn format_speaker_missing_error(locale: &str) -> String {
    if is_english_locale(locale) {
        "Speaker profile not found".into()
    } else {
        "未找到该说话人档案".into()
    }
}

pub fn format_transcribe_http_error(status: u16, _body: &str, locale: &str) -> String {
    match status {
        429 => format_transcribe_busy_error(locale),
        503 => format_transcribe_loading_error(locale),
        500 => format_transcribe_server_error(locale),
        _ => {
            if is_english_locale(locale) {
                format!("Voice engine HTTP {status}")
            } else {
                format!("语音引擎返回错误 ({status})")
            }
        }
    }
}

pub fn format_transcribe_reqwest_error(error: &reqwest::Error, settings: &AppSettings) -> String {
    let message = error.to_string().to_ascii_lowercase();
    if error.is_timeout() || message.contains("timed out") || message.contains("timeout") {
        format_transcribe_timeout_error(&settings.locale)
    } else {
        format_transcribe_connect_error(&settings.locale, &settings.asr_url())
    }
}

pub fn waking_engine_message(locale: &str) -> &'static str {
    if is_english_locale(locale) {
        "Waking local voice engine…"
    } else {
        "正在唤醒本地语音引擎…"
    }
}

pub fn resolve_launch_plan(
    repo: &Path,
    model_path: &str,
    port: u16,
) -> Result<LaunchPlan, String> {
    let extra = [
        "--model-path".to_string(),
        model_path.to_string(),
        "--host".to_string(),
        "127.0.0.1".to_string(),
        "--port".to_string(),
        port.to_string(),
    ];
    let server_exe = repo
        .join(".venv")
        .join("Scripts")
        .join("whisper-cs-asr-server.exe");
    if server_exe.is_file() {
        return Ok(LaunchPlan {
            program: server_exe,
            args: extra.to_vec(),
            current_dir: repo.to_path_buf(),
        });
    }
    let python = repo.join(".venv").join("Scripts").join("python.exe");
    if python.is_file() {
        let mut args = vec!["-m".into(), "whisper_cs_asr.server".into()];
        args.extend(extra);
        return Ok(LaunchPlan {
            program: python,
            args,
            current_dir: repo.to_path_buf(),
        });
    }
    let mut args = vec!["run".into(), "whisper-cs-asr-server".into()];
    args.extend(extra);
    Ok(LaunchPlan {
        program: PathBuf::from("uv"),
        args,
        current_dir: repo.to_path_buf(),
    })
}

pub fn spawn_engine(plan: &LaunchPlan) -> Result<Child, String> {
    let mut cmd = Command::new(&plan.program);
    cmd.args(&plan.args)
        .current_dir(&plan.current_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in PROXY_ENV_KEYS {
        cmd.env_remove(key);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map_err(|e| format!("spawn voice engine: {e}"))
}

fn attach_log_pump(child: &mut Child, logs: Arc<Mutex<VecDeque<String>>>) {
    if let Some(stdout) = child.stdout.take() {
        spawn_line_reader(stdout, Arc::clone(&logs));
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_line_reader(stderr, logs);
    }
}

fn spawn_line_reader<R: std::io::Read + Send + 'static>(reader: R, logs: Arc<Mutex<VecDeque<String>>>) {
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        let mut buf = BufReader::new(reader);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match buf.read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&bytes).trim_end().to_string();
                    let mut guard = lock(&logs);
                    guard.push_back(line);
                    while guard.len() > LOG_LIMIT {
                        guard.pop_front();
                    }
                }
                Err(_) => break,
            }
        }
    });
}

pub fn glossary_terms_from_value(value: &Value) -> Vec<String> {
    match value {
        Value::String(s) => split_terms(s),
        Value::Array(items) => {
            let mut terms = Vec::new();
            for item in items {
                match item {
                    Value::String(s) => terms.extend(split_terms(s)),
                    Value::Object(map) => {
                        for key in ["term", "name", "text", "word", "hotword", "value"] {
                            if let Some(Value::String(s)) = map.get(key) {
                                terms.extend(split_terms(s));
                            }
                        }
                    }
                    other => terms.extend(glossary_terms_from_value(other)),
                }
            }
            dedupe_terms(terms)
        }
        Value::Object(map) => {
            for key in ["terms", "hotwords", "glossary", "domain_glossary", "items", "data"] {
                if let Some(inner) = map.get(key) {
                    return glossary_terms_from_value(inner);
                }
            }
            if let Some(Value::String(s)) = map.get("hotwords_string") {
                return split_terms(s);
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn split_terms(raw: &str) -> Vec<String> {
    raw.split([',', '，', ';', '；', '\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn dedupe_terms(terms: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for term in terms {
        let key = term.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(term);
        }
    }
    out
}

fn trim_slash(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

fn http_client_with_timeout(timeout: Duration) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())
}

fn transcribe_client() -> Result<reqwest::Client, String> {
    http_client_with_timeout(Duration::from_secs(120))
}

pub fn parse_health_payload(status: u16, body: &str, network_error: Option<String>) -> HealthStatus {
    let value = serde_json::from_str::<Value>(body).unwrap_or(Value::Null);
    let ok = (200..300).contains(&status);
    HealthStatus {
        ok,
        status,
        model: json_string(&value, "model"),
        model_path: json_string(&value, "model_path"),
        device: json_string(&value, "device"),
        compute_type: json_string(&value, "compute_type"),
        vram_mb: json_f64(&value, "vram_mb"),
        cold_start_sec: json_f64(&value, "cold_start_sec"),
        speaker_encoder: json_string(&value, "speaker_encoder"),
        error: if ok { None } else { network_error },
    }
}

fn json_string(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn json_f64(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(|item| {
        item.as_f64()
            .or_else(|| item.as_u64().map(|n| n as f64))
            .or_else(|| item.as_i64().map(|n| n as f64))
    })
}

pub async fn check_asr_health(url: &str) -> HealthStatus {
    let client = match http_client_with_timeout(Duration::from_secs(2)) {
        Ok(c) => c,
        Err(_) => return HealthStatus::down(0, Some("unreachable".into())),
    };
    let endpoint = format!("{}/health", trim_slash(url));
    match client.get(endpoint).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            parse_health_payload(status, &body, None)
        }
        Err(error) => {
            let message = error.to_string().to_ascii_lowercase();
            let label = if error.is_timeout() || message.contains("timed out") {
                "timeout"
            } else {
                "unreachable"
            };
            HealthStatus::down(0, Some(label.into()))
        }
    }
}

pub async fn fetch_kora_glossary(kora_url: &str) -> Result<String, String> {
    let terms = fetch_kora_glossary_terms(kora_url).await?;
    Ok(glossary_text_from_body(&terms.join(", ")))
}

async fn fetch_kora_glossary_terms(kora_url: &str) -> Result<Vec<String>, String> {
    let client = match reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(800))
        .build()
    {
        Ok(c) => c,
        Err(error) => return Err(error.to_string()),
    };
    let endpoint = format!("{}/v1/glossary", trim_slash(kora_url));
    let resp = client
        .get(endpoint)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("kora HTTP {}", resp.status().as_u16()));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    Ok(glossary_terms_from_body(&body))
}

pub fn glossary_text_from_body(body: &str) -> String {
    glossary_terms_from_body(body).join(", ")
}

fn glossary_terms_from_body(body: &str) -> Vec<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return glossary_terms_from_value(&value);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return Vec::new();
    }
    split_terms(trimmed)
}

pub async fn fetch_feedback_hotwords(asr_url: &str) -> Vec<String> {
    let Ok(client) = http_client_with_timeout(Duration::from_millis(500)) else {
        return Vec::new();
    };
    let endpoint = format!("{}/v1/feedback/hotwords?limit=50", trim_slash(asr_url));
    let Ok(resp) = client.get(endpoint).send().await else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(body) = resp.text().await else {
        return Vec::new();
    };
    glossary_terms_from_body(&body)
}

pub async fn switch_model_in_place(
    asr_url: &str,
    model_path: &str,
    model_name: Option<&str>,
    locale: &str,
) -> Result<SwitchOutcome, String> {
    let client = http_client_with_timeout(Duration::from_secs(60))
        .map_err(|_| format_transcribe_connect_error(locale, asr_url))?;
    let endpoint = format!("{}/v1/models/switch", trim_slash(asr_url));
    let mut payload = serde_json::json!({ "model_path": model_path });
    if let Some(name) = model_name.map(str::trim).filter(|name| !name.is_empty()) {
        payload["model_name"] = Value::String(name.to_string());
    }
    let resp = match client.post(endpoint).json(&payload).send().await {
        Ok(resp) => resp,
        Err(error) => {
            let message = error.to_string().to_ascii_lowercase();
            if error.is_timeout() || message.contains("timed out") || message.contains("timeout") {
                return Err(format_transcribe_timeout_error(locale));
            }
            return Err(format_transcribe_connect_error(locale, asr_url));
        }
    };
    let status = resp.status().as_u16();
    if matches!(status, 404 | 405 | 501) {
        return Ok(SwitchOutcome::Unsupported);
    }
    let body = resp.text().await.unwrap_or_default();
    if status == 200 {
        return Ok(SwitchOutcome::Switched(parse_health_payload(200, &body, None)));
    }
    Err(format_switch_error(status, locale))
}

pub async fn sync_kora_asr_url(kora_url: &str, asr_url: &str, locale: &str) -> Result<String, String> {
    let client = http_client_with_timeout(Duration::from_secs(2))
        .map_err(|_| format_kora_offline(locale))?;
    let endpoint = format!("{}/v1/asr/config", trim_slash(kora_url));
    let normalized = trim_slash(asr_url).to_string();
    let resp = client
        .put(endpoint)
        .json(&serde_json::json!({ "asr_server_url": normalized }))
        .send()
        .await
        .map_err(|_| format_kora_offline(locale))?;
    if !resp.status().is_success() {
        return Err(format_kora_offline(locale));
    }
    let body = resp.text().await.unwrap_or_default();
    if let Ok(value) = serde_json::from_str::<Value>(&body) {
        if let Some(url) = json_string(&value, "asr_server_url") {
            return Ok(trim_slash(&url).to_string());
        }
    }
    Ok(normalized)
}

pub async fn transcribe_wav(
    wav_bytes: Vec<u8>,
    settings: &AppSettings,
    fg: &ForegroundContext,
) -> Result<Transcript, String> {
    let started = std::time::Instant::now();
    let inject = context::should_inject_glossary(settings.app_aware_context, fg.kind);
    let (prompt, hotwords) = if inject {
        let kora_terms = if settings.kora_glossary_enabled {
            fetch_kora_glossary_terms(&settings.kora_server_url)
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let feedback_terms = if settings.feedback_hotwords_enabled {
            fetch_feedback_hotwords(&settings.asr_url()).await
        } else {
            Vec::new()
        };
        let budgeted = context::build_budgeted_prompt(
            &settings.custom_prompt,
            &kora_terms,
            &feedback_terms,
            context::MAX_PROMPT_TOKENS,
        );
        (budgeted.prompt, budgeted.hotwords)
    } else {
        (String::new(), String::new())
    };
    let client = transcribe_client().map_err(|_| {
        format_transcribe_connect_error(&settings.locale, &settings.asr_url())
    })?;
    let file = reqwest::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|_| format_transcribe_server_error(&settings.locale))?;
    let mut form = reqwest::multipart::Form::new()
        .part("file", file)
        .text("prompt", prompt)
        .text("denoise", settings.denoise.clone())
        .text(
            "glossary_postprocess",
            if settings.glossary_postprocess {
                "true"
            } else {
                "false"
            },
        );
    if !hotwords.trim().is_empty() {
        form = form.text("hotwords", hotwords);
    }
    let language = settings.language.trim();
    if !language.is_empty() && !language.eq_ignore_ascii_case("auto") {
        form = form.text("language", language.to_string());
    }
    if !settings.speaker_profile.trim().is_empty() {
        form = form.text("speaker_profile", settings.speaker_profile.clone());
    }
    let endpoint = format!(
        "{}/v1/audio/transcriptions",
        trim_slash(&settings.asr_url())
    );
    let resp = match client.post(endpoint).multipart(form).send().await {
        Ok(resp) => resp,
        Err(error) => return Err(format_transcribe_reqwest_error(&error, settings)),
    };
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format_transcribe_http_error(status, &body, &settings.locale));
    }
    let value: Value = resp
        .json()
        .await
        .map_err(|_| format_transcribe_server_error(&settings.locale))?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if text.trim().is_empty() {
        return Err(format_empty_transcript(&settings.locale));
    }
    let latency_ms = value
        .get("latency_ms")
        .and_then(Value::as_u64)
        .or_else(|| value.get("duration_ms").and_then(Value::as_u64))
        .unwrap_or_else(|| u64::try_from(started.elapsed().as_millis()).unwrap_or(0));
    let model = value
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    Ok(Transcript {
        text,
        latency_ms,
        model,
    })
}

pub async fn send_feedback(
    asr_url: &str,
    original_text: &str,
    corrected_text: &str,
    audio_wav: Option<Vec<u8>>,
    locale: &str,
) -> Result<(), String> {
    let client = transcribe_client().map_err(|_| format_feedback_error(locale))?;
    let endpoint = format!("{}/v1/feedback", trim_slash(asr_url));
    let request = if let Some(bytes) = audio_wav.filter(|bytes| !bytes.is_empty()) {
        let file = reqwest::multipart::Part::bytes(bytes)
            .file_name("clip.wav")
            .mime_str("audio/wav")
            .map_err(|_| format_feedback_error(locale))?;
        let form = reqwest::multipart::Form::new()
            .text("asr_raw", original_text.to_string())
            .text("user_corrected", corrected_text.to_string())
            .part("audio", file);
        client.post(endpoint).multipart(form)
    } else {
        client.post(endpoint).json(&serde_json::json!({
            "asr_raw": original_text,
            "user_corrected": corrected_text,
        }))
    };
    let resp = request
        .send()
        .await
        .map_err(|_| format_feedback_error(locale))?;
    if !resp.status().is_success() {
        return Err(format_feedback_error(locale));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpeakerProfile {
    pub name: String,
    #[serde(default)]
    pub encoder: Option<String>,
    #[serde(default)]
    pub num_clips: Option<u64>,
    #[serde(default)]
    pub total_duration_sec: Option<f64>,
    #[serde(default)]
    pub created_at: Option<String>,
}

impl SpeakerProfile {
    fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            encoder: None,
            num_clips: None,
            total_duration_sec: None,
            created_at: None,
        }
    }
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
    )
}

pub fn is_safe_speaker_name(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains("..")
}

pub fn is_valid_enroll_speaker_name(name: &str) -> bool {
    let trimmed = name.trim();
    is_safe_speaker_name(trimmed)
        && trimmed
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || is_cjk_char(c))
}

fn encode_path_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn parse_speakers_payload(body: &str) -> Result<Vec<SpeakerProfile>, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let items = value.get("data").unwrap_or(&value);
    let array = items
        .as_array()
        .ok_or_else(|| "invalid speakers payload".to_string())?;
    let mut profiles = Vec::new();
    for item in array {
        if let Ok(profile) = serde_json::from_value::<SpeakerProfile>(item.clone()) {
            if !profile.name.trim().is_empty() {
                profiles.push(profile);
            }
        }
    }
    Ok(profiles)
}

fn parse_enrolled_speaker(body: &str, fallback_name: &str) -> SpeakerProfile {
    match serde_json::from_str::<SpeakerProfile>(body) {
        Ok(mut profile) => {
            if profile.name.trim().is_empty() {
                profile.name = fallback_name.to_string();
            }
            profile
        }
        Err(_) => SpeakerProfile::named(fallback_name),
    }
}

pub async fn list_speakers(asr_url: &str, locale: &str) -> Result<Vec<SpeakerProfile>, String> {
    let client = http_client_with_timeout(Duration::from_secs(2))
        .map_err(|_| format_speaker_list_error(locale))?;
    let endpoint = format!("{}/v1/speakers", trim_slash(asr_url));
    let resp = match client.get(endpoint).send().await {
        Ok(resp) => resp,
        Err(_) => return Err(format_speaker_list_error(locale)),
    };
    if !resp.status().is_success() {
        return Err(format_speaker_list_error(locale));
    }
    let body = resp
        .text()
        .await
        .map_err(|_| format_speaker_list_error(locale))?;
    parse_speakers_payload(&body).map_err(|_| format_speaker_list_error(locale))
}

pub async fn enroll_speaker_wav(
    asr_url: &str,
    name: &str,
    wav_bytes: Vec<u8>,
    locale: &str,
) -> Result<SpeakerProfile, String> {
    let trimmed = name.trim();
    if !is_valid_enroll_speaker_name(trimmed) {
        return Err(format_speaker_name_error(locale));
    }
    let client = http_client_with_timeout(Duration::from_secs(30))
        .map_err(|_| format_speaker_enroll_error(locale))?;
    let file = reqwest::multipart::Part::bytes(wav_bytes)
        .file_name("enroll.wav")
        .mime_str("audio/wav")
        .map_err(|_| format_speaker_enroll_error(locale))?;
    let form = reqwest::multipart::Form::new()
        .text("name", trimmed.to_string())
        .part("file", file);
    let endpoint = format!("{}/v1/speakers/enroll", trim_slash(asr_url));
    let resp = match client.post(endpoint).multipart(form).send().await {
        Ok(resp) => resp,
        Err(_) => return Err(format_speaker_enroll_error(locale)),
    };
    if !resp.status().is_success() {
        return Err(format_speaker_enroll_error(locale));
    }
    let body = resp
        .text()
        .await
        .map_err(|_| format_speaker_enroll_error(locale))?;
    Ok(parse_enrolled_speaker(&body, trimmed))
}

pub async fn delete_speaker(asr_url: &str, name: &str, locale: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if !is_safe_speaker_name(trimmed) {
        return Err(format_speaker_name_error(locale));
    }
    let client = http_client_with_timeout(Duration::from_secs(5))
        .map_err(|_| format_speaker_delete_error(locale))?;
    let endpoint = format!(
        "{}/v1/speakers/{}",
        trim_slash(asr_url),
        encode_path_segment(trimmed)
    );
    let resp = match client.delete(endpoint).send().await {
        Ok(resp) => resp,
        Err(_) => return Err(format_speaker_delete_error(locale)),
    };
    let status = resp.status().as_u16();
    if status == 404 {
        return Err(format_speaker_missing_error(locale));
    }
    if !resp.status().is_success() {
        return Err(format_speaker_delete_error(locale));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wf-engine-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn strip_windows_unc_prefix() {
        assert_eq!(
            strip_windows_prefix(r"\\?\D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo"),
            r"D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo"
        );
        assert_eq!(strip_windows_prefix(r"D:\models"), r"D:\models");
    }

    #[test]
    fn launch_plan_prefers_venv_server_then_python_then_uv() {
        let repo = scratch();
        let venv = repo.join(".venv").join("Scripts");
        fs::create_dir_all(&venv).unwrap();

        let uv = resolve_launch_plan(&repo, r"D:\model", 18000).unwrap();
        assert_eq!(uv.program, PathBuf::from("uv"));
        assert_eq!(uv.args[0], "run");
        assert_eq!(uv.args[1], "whisper-cs-asr-server");
        assert!(uv.args.contains(&"--model-path".to_string()));
        assert!(uv.args.contains(&"127.0.0.1".to_string()));

        fs::write(venv.join("python.exe"), b"fake").unwrap();
        let py = resolve_launch_plan(&repo, r"D:\model", 18000).unwrap();
        assert_eq!(py.program, venv.join("python.exe"));
        assert_eq!(py.args[0], "-m");
        assert_eq!(py.args[1], "whisper_cs_asr.server");

        fs::write(venv.join("whisper-cs-asr-server.exe"), b"fake").unwrap();
        let exe = resolve_launch_plan(&repo, r"D:\model", 18000).unwrap();
        assert_eq!(exe.program, venv.join("whisper-cs-asr-server.exe"));
        assert_eq!(
            exe.args,
            vec![
                "--model-path",
                r"D:\model",
                "--host",
                "127.0.0.1",
                "--port",
                "18000"
            ]
        );
        let _ = fs::remove_dir_all(repo);
    }

    #[test]
    fn glossary_parser_reads_kora_payloads() {
        let json = serde_json::json!({
            "domain_glossary": ["MAPPO", "MEC", "Multi-UAV"]
        });
        assert_eq!(
            glossary_terms_from_value(&json),
            vec!["MAPPO", "MEC", "Multi-UAV"]
        );

        let items = serde_json::json!({
            "terms": [
                {"term": "凸优化"},
                {"name": "GRPO"}
            ]
        });
        assert_eq!(glossary_terms_from_value(&items), vec!["凸优化", "GRPO"]);

        let csv = Value::String("a, b; c".into());
        assert_eq!(glossary_terms_from_value(&csv), vec!["a", "b", "c"]);
    }

    #[test]
    fn glossary_body_without_terms_is_empty() {
        assert_eq!(glossary_text_from_body(r#"{"ok":true,"count":0}"#), "");
        assert_eq!(glossary_text_from_body("MAPPO, MEC"), "MAPPO, MEC");
        assert_eq!(glossary_text_from_body(""), "");
    }

    #[test]
    fn ct2_export_dir_uses_parent_folder_as_display_name() {
        let dir = PathBuf::from(r"D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo\ct2_int8_fp16");
        assert_eq!(
            model_dir_display_name(
                &dir,
                r"D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo\ct2_int8_fp16"
            ),
            "exp13_v6_large_v3_grpo"
        );
        let soup = PathBuf::from(r"D:\hf_cache\exported\v4\soups\soup_demo_mix\ct2_int8_fp16");
        assert_eq!(
            model_dir_display_name(&soup, soup.to_string_lossy().as_ref()),
            "soup_demo_mix"
        );
        let prefix = PathBuf::from(r"D:\models\v5-turbo-fast\CT2_FLOAT16");
        assert_eq!(
            model_dir_display_name(&prefix, prefix.to_string_lossy().as_ref()),
            "v5-turbo-fast"
        );
        let plain = PathBuf::from(r"D:\models\v6-large-v3-pro");
        assert_eq!(
            model_dir_display_name(&plain, plain.to_string_lossy().as_ref()),
            "v6-large-v3-pro"
        );
    }

    #[test]
    fn friendly_transcribe_errors_are_localized() {
        let zh = format_transcribe_connect_error("zh-CN", "http://127.0.0.1:18000");
        assert!(zh.contains("无法连接本地语音引擎 (127.0.0.1:18000)"));
        assert!(!zh.contains("error sending request"));
        assert_eq!(
            format_transcribe_connect_error("en", "http://127.0.0.1:18000"),
            "Local voice engine unreachable"
        );
        assert_eq!(
            format_transcribe_timeout_error("zh-CN"),
            "语音转写超时，请稍后重试"
        );
        assert_eq!(format_transcribe_timeout_error("en"), "Transcription timed out");
        assert_eq!(
            format_transcribe_busy_error("zh-CN"),
            "语音引擎繁忙，请稍候再试"
        );
        assert_eq!(format_transcribe_busy_error("en"), "Voice engine busy (429)");
        assert_eq!(
            format_transcribe_http_error(429, "slow down", "en"),
            "Voice engine busy (429)"
        );
        assert_eq!(
            format_transcribe_http_error(503, "loading", "en"),
            "Voice engine is still loading, please retry"
        );
        assert_eq!(
            format_transcribe_http_error(500, "boom", "zh-CN"),
            "语音引擎内部错误，请查看引擎日志"
        );
        assert_eq!(format_empty_transcript("en"), "No speech detected");
        assert_eq!(
            format_paste_fallback("zh-CN"),
            "已复制到剪贴板，请按 Ctrl+V 粘贴"
        );
        assert_eq!(
            history_model_label(r"D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo\ct2_int8_fp16"),
            "exp13_v6_large_v3_grpo"
        );
        assert_eq!(waking_engine_message("zh-CN"), "正在唤醒本地语音引擎…");
        assert_eq!(waking_engine_message("en"), "Waking local voice engine…");
    }

    #[test]
    fn should_start_managed_engine_requires_model_repo_and_flag() {
        let root = scratch();
        let mut settings = AppSettings {
            asr_mode: "managed".into(),
            auto_start_engine: true,
            model_path: String::new(),
            repo_path: root.to_string_lossy().into_owned(),
            ..AppSettings::default()
        };
        assert!(!should_start_managed_engine(&settings, true));
        assert!(!should_start_managed_engine(&settings, false));
        settings.model_path = r"D:\models\v6-large-v3-pro".into();
        assert!(should_start_managed_engine(&settings, false));
        settings.auto_start_engine = false;
        assert!(!should_start_managed_engine(&settings, false));
        settings.auto_start_engine = true;
        settings.asr_mode = "external".into();
        assert!(!should_start_managed_engine(&settings, false));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parse_health_payload_reads_runtime_fields() {
        let body = r#"{
            "loaded": true,
            "model": "v6-large-v3-pro",
            "model_path": "D:\\models\\v6-large-v3-pro",
            "device": "cuda",
            "compute_type": "int8_float16",
            "vram_mb": 2040.5,
            "cold_start_sec": 1.25,
            "speaker_encoder": "cam++"
        }"#;
        let health = parse_health_payload(200, body, None);
        assert!(health.ok);
        assert_eq!(health.status, 200);
        assert_eq!(health.model.as_deref(), Some("v6-large-v3-pro"));
        assert_eq!(health.device.as_deref(), Some("cuda"));
        assert_eq!(health.compute_type.as_deref(), Some("int8_float16"));
        assert_eq!(health.vram_mb, Some(2040.5));
        assert_eq!(health.cold_start_sec, Some(1.25));
        assert_eq!(health.speaker_encoder.as_deref(), Some("cam++"));
        let loading = parse_health_payload(503, r#"{"loaded":false}"#, None);
        assert!(!loading.ok);
        assert_eq!(loading.status, 503);
    }

    #[test]
    fn engine_status_marks_shared_instance_when_health_ok() {
        let mut engine = ManagedEngine::default();
        let idle = engine.status("managed", false);
        assert!(!idle.running);
        assert!(!idle.managed_by_self);
        assert!(!idle.shared_instance);
        let shared = engine.status("managed", true);
        assert!(shared.running);
        assert!(!shared.managed_by_self);
        assert!(shared.shared_instance);
    }

    #[test]
    fn parse_speakers_payload_reads_data_wrapper_and_raw_array() {
        let wrapped = r#"{
            "object": "list",
            "data": [
                {
                    "name": "alice",
                    "encoder": "cam++",
                    "num_clips": 2,
                    "total_duration_sec": 4.5,
                    "created_at": "2026-01-01T00:00:00Z"
                },
                {"name": "bob"}
            ]
        }"#;
        let profiles = parse_speakers_payload(wrapped).unwrap();
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].name, "alice");
        assert_eq!(profiles[0].encoder.as_deref(), Some("cam++"));
        assert_eq!(profiles[0].num_clips, Some(2));
        assert_eq!(profiles[0].total_duration_sec, Some(4.5));
        assert_eq!(profiles[1].name, "bob");
        assert!(profiles[1].encoder.is_none());

        let raw = r#"[{"name":"carol","num_clips":1}]"#;
        let raw_profiles = parse_speakers_payload(raw).unwrap();
        assert_eq!(raw_profiles.len(), 1);
        assert_eq!(raw_profiles[0].name, "carol");
        assert_eq!(raw_profiles[0].num_clips, Some(1));
        assert!(parse_speakers_payload("{not-json").is_err());
        assert!(parse_speakers_payload(r#"{"ok":true}"#).is_err());
    }

    #[test]
    fn speaker_name_validation_rejects_unsafe_values() {
        assert!(is_valid_enroll_speaker_name("alice"));
        assert!(is_valid_enroll_speaker_name(" Owner_1 "));
        assert!(is_valid_enroll_speaker_name("张三"));
        assert!(!is_valid_enroll_speaker_name(""));
        assert!(!is_valid_enroll_speaker_name("   "));
        assert!(!is_valid_enroll_speaker_name("../bad"));
        assert!(!is_valid_enroll_speaker_name("a/b"));
        assert!(!is_valid_enroll_speaker_name(r"a\b"));
        assert!(!is_valid_enroll_speaker_name("has space"));
        assert!(is_safe_speaker_name("alice"));
        assert!(!is_safe_speaker_name(""));
        assert!(!is_safe_speaker_name("   "));
        assert!(!is_safe_speaker_name("foo/bar"));
        assert!(!is_safe_speaker_name("foo..bar"));
        let partial = parse_enrolled_speaker("{}", "dave");
        assert_eq!(partial.name, "dave");
        let named = parse_enrolled_speaker(r#"{"name":"erin","num_clips":3}"#, "fallback");
        assert_eq!(named.name, "erin");
        assert_eq!(named.num_clips, Some(3));
    }

    #[test]
    fn speaker_errors_are_localized() {
        assert_eq!(
            format_speaker_list_error("en"),
            "Could not load speaker profiles"
        );
        assert!(format_speaker_list_error("zh-CN").contains("说话人"));
        assert!(!format_speaker_list_error("zh-CN").contains("error sending request"));
        assert_eq!(
            format_speaker_enroll_error("en"),
            "Could not enroll the speaker profile"
        );
        assert!(format_speaker_enroll_error("zh-CN").contains("声纹"));
        assert_eq!(
            format_speaker_delete_error("en"),
            "Could not delete the speaker profile"
        );
        assert!(format_speaker_name_error("zh-CN").contains("名称无效"));
        assert_eq!(format_speaker_missing_error("en"), "Speaker profile not found");
        assert_eq!(format_speaker_missing_error("zh-CN"), "未找到该说话人档案");
    }
}
