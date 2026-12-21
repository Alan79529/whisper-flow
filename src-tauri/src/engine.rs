use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{app_data_dir, AppSettings, DEFAULT_REPO_PATH};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LOG_LIMIT: usize = 80;
const MODEL_WALK_DEPTH: usize = 3;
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
const MODEL_SEARCH_ROOTS: &[&str] = &[
    r"D:\hf_cache\exported\v2_4way",
    r"D:\hf_cache\exported",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredModel {
    pub path: String,
    pub name: String,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoverResult {
    pub models: Vec<DiscoveredModel>,
    pub repo_path: String,
    pub recommended_model: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub current_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthStatus {
    pub ok: bool,
    pub status: u16,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Transcript {
    pub text: String,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub model_path: Option<String>,
    pub logs: Vec<String>,
    pub asr_mode: String,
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
    pub fn status(&mut self, asr_mode: &str) -> EngineStatus {
        self.reap_if_exited();
        let logs = lock(&self.logs).iter().cloned().collect();
        EngineStatus {
            running: self.child.is_some(),
            pid: self.child.as_ref().map(Child::id),
            model_path: self.model_path.clone(),
            logs,
            asr_mode: asr_mode.to_string(),
        }
    }

    pub fn start(&mut self, settings: &AppSettings) -> Result<EngineStatus, String> {
        self.stop(&settings.asr_mode);
        if settings.asr_mode != "managed" {
            self.model_path = Some(settings.model_path.clone());
            return Ok(self.status(&settings.asr_mode));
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
        Ok(self.status(&settings.asr_mode))
    }

    pub fn take_child(&mut self) -> Option<Child> {
        self.child.take()
    }

    pub fn stop(&mut self, asr_mode: &str) -> EngineStatus {
        if let Some(child) = self.child.take() {
            shutdown_child(child);
        }
        self.status(asr_mode)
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
    let mut roots: Vec<PathBuf> = MODEL_SEARCH_ROOTS.iter().map(PathBuf::from).collect();
    roots.push(app_data_dir().join("models"));
    discover_models_in(&roots, DEFAULT_REPO_PATH)
}

pub fn discover_models_in(roots: &[PathBuf], repo_path: &str) -> DiscoverResult {
    let mut models = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for root in roots {
        for dir in walk_model_dirs(root, MODEL_WALK_DEPTH) {
            let path = strip_windows_prefix(&dir.to_string_lossy());
            if !seen.insert(path.clone()) {
                continue;
            }
            let name = model_dir_display_name(&dir, &path);
            let recommended = name.to_ascii_lowercase().contains("exp07_dpo_grpo")
                || path.to_ascii_lowercase().contains("exp07_dpo_grpo");
            models.push(DiscoveredModel {
                path,
                name,
                recommended,
            });
        }
    }
    models.sort_by(|a, b| b.recommended.cmp(&a.recommended).then(a.name.cmp(&b.name)));
    let recommended_model = models
        .iter()
        .find(|m| m.recommended)
        .or_else(|| models.first())
        .map(|m| m.path.clone());
    let repo = PathBuf::from(repo_path);
    let repo_path = if repo.is_dir() {
        strip_windows_prefix(&repo.to_string_lossy())
    } else {
        repo_path.to_string()
    };
    DiscoverResult {
        models,
        repo_path,
        recommended_model,
    }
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
        "正在唤醒本机 RTX 4060 语音引擎…"
    }
}

fn walk_model_dirs(root: &Path, max_depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk_model_dirs_rec(root, 0, max_depth, &mut found);
    found
}

fn walk_model_dirs_rec(dir: &Path, depth: usize, max_depth: usize, found: &mut Vec<PathBuf>) {
    if depth > max_depth {
        return;
    }
    if dir.join("model.bin").is_file() {
        found.push(dir.to_path_buf());
        return;
    }
    if depth == max_depth {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_model_dirs_rec(&path, depth + 1, max_depth, found);
        }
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

pub fn merge_prompt(glossary: &str, custom_prompt: &str) -> String {
    let glossary = glossary.trim();
    let custom = custom_prompt.trim();
    match (glossary.is_empty(), custom.is_empty()) {
        (true, true) => String::new(),
        (true, false) => custom.to_string(),
        (false, true) => glossary.to_string(),
        (false, false) => format!("{glossary}\n{custom}"),
    }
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

pub async fn check_asr_health(url: &str) -> HealthStatus {
    let client = match http_client_with_timeout(Duration::from_secs(2)) {
        Ok(c) => c,
        Err(error) => {
            return HealthStatus {
                ok: false,
                status: 0,
                error: Some(error),
            };
        }
    };
    let endpoint = format!("{}/health", trim_slash(url));
    match client.get(endpoint).send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            HealthStatus {
                ok: resp.status().is_success(),
                status,
                error: None,
            }
        }
        Err(error) => HealthStatus {
            ok: false,
            status: 0,
            error: Some(error.to_string()),
        },
    }
}

pub async fn fetch_kora_glossary(kora_url: &str) -> Result<String, String> {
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
    Ok(glossary_text_from_body(&body))
}

pub fn glossary_text_from_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return glossary_terms_from_value(&value).join(", ");
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return String::new();
    }
    trimmed.to_string()
}

pub async fn transcribe_wav(
    wav_bytes: Vec<u8>,
    settings: &AppSettings,
) -> Result<Transcript, String> {
    let started = std::time::Instant::now();
    let glossary = if settings.kora_glossary_enabled {
        fetch_kora_glossary(&settings.kora_server_url)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    let prompt = merge_prompt(&glossary, &settings.custom_prompt);
    let client = transcribe_client()?;
    let file = reqwest::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|e| e.to_string())?;
    let mut form = reqwest::multipart::Form::new()
        .part("file", file)
        .text("prompt", prompt)
        .text("denoise", settings.denoise.clone());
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
    let value: Value = resp.json().await.map_err(|e| e.to_string())?;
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
    Ok(Transcript { text, latency_ms })
}

pub async fn send_feedback(
    asr_url: &str,
    original_text: &str,
    corrected_text: &str,
) -> Result<(), String> {
    let client = transcribe_client()?;
    let endpoint = format!("{}/v1/feedback", trim_slash(asr_url));
    let resp = client
        .post(endpoint)
        .json(&serde_json::json!({
            "asr_raw": original_text,
            "user_corrected": corrected_text,
        }))
        .send()
        .await
        .map_err(|e| format!("feedback: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("feedback HTTP {status}: {body}"));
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

    fn touch_model(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("model.bin"), b"x").unwrap();
    }

    #[test]
    fn strip_windows_unc_prefix() {
        assert_eq!(
            strip_windows_prefix(r"\\?\D:\hf_cache\exported\exp07_dpo_grpo"),
            r"D:\hf_cache\exported\exp07_dpo_grpo"
        );
        assert_eq!(strip_windows_prefix(r"D:\models"), r"D:\models");
    }

    #[test]
    fn discovers_ct2_models_and_marks_exp07_recommended() {
        let root = scratch();
        let v2 = root.join("v2_4way");
        touch_model(&v2.join("exp07_dpo_grpo"));
        touch_model(&v2.join("soup_dpo50_grpo50"));
        touch_model(&root.join("other_model"));
        fs::create_dir_all(root.join("a").join("b").join("c").join("d")).unwrap();
        fs::write(
            root.join("a").join("b").join("c").join("d").join("model.bin"),
            b"too-deep",
        )
        .unwrap();
        touch_model(&root.join("a").join("b").join("c_ok"));

        let result = discover_models_in(std::slice::from_ref(&root), r"D:\missing-repo");
        let names: Vec<_> = result.models.iter().map(|m| m.name.as_str()).collect();
        assert!(names.contains(&"exp07_dpo_grpo"));
        assert!(names.contains(&"soup_dpo50_grpo50"));
        assert!(names.contains(&"other_model"));
        assert!(names.contains(&"c_ok"));
        assert!(!names.contains(&"d"));
        let rec = result
            .models
            .iter()
            .find(|m| m.name == "exp07_dpo_grpo")
            .unwrap();
        assert!(rec.recommended);
        assert_eq!(
            result.recommended_model.as_deref(),
            Some(rec.path.as_str())
        );
        let _ = fs::remove_dir_all(root);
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
    fn merge_prompt_joins_glossary_and_custom() {
        assert_eq!(merge_prompt("  ", "  "), "");
        assert_eq!(merge_prompt("MAPPO, MEC", ""), "MAPPO, MEC");
        assert_eq!(merge_prompt("", "be concise"), "be concise");
        assert_eq!(
            merge_prompt("MAPPO, MEC", "be concise"),
            "MAPPO, MEC\nbe concise"
        );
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
        assert_eq!(
            glossary_text_from_body(r#"{"ok":true,"count":0}"#),
            ""
        );
        assert_eq!(glossary_text_from_body("MAPPO, MEC"), "MAPPO, MEC");
        assert_eq!(glossary_text_from_body(""), "");
    }

    #[test]
    fn ct2_export_dir_uses_parent_folder_as_display_name() {
        let dir = PathBuf::from(r"D:\hf_cache\exported\v2_4way\exp07_dpo_grpo\ct2_int8_fp16");
        assert_eq!(
            model_dir_display_name(&dir, r"D:\hf_cache\exported\v2_4way\exp07_dpo_grpo\ct2_int8_fp16"),
            "exp07_dpo_grpo"
        );
        let soup = PathBuf::from(r"D:\hf_cache\exported\v2_4way\soup_dpo50_grpo50\ct2_int8_fp16");
        assert_eq!(
            model_dir_display_name(&soup, soup.to_string_lossy().as_ref()),
            "soup_dpo50_grpo50"
        );
        let prefix = PathBuf::from(r"D:\models\exp07_dpo_grpo\CT2_FLOAT16");
        assert_eq!(
            model_dir_display_name(&prefix, prefix.to_string_lossy().as_ref()),
            "exp07_dpo_grpo"
        );
        let plain = PathBuf::from(r"D:\models\exp07_dpo_grpo");
        assert_eq!(
            model_dir_display_name(&plain, plain.to_string_lossy().as_ref()),
            "exp07_dpo_grpo"
        );

        let root = scratch();
        let nested = root.join("exp07_dpo_grpo").join("ct2_int8_fp16");
        touch_model(&nested);
        let result = discover_models_in(std::slice::from_ref(&root), r"D:\missing-repo");
        let found = result
            .models
            .iter()
            .find(|model| model.path.replace('\\', "/").ends_with("exp07_dpo_grpo/ct2_int8_fp16")
                || model.path.ends_with("ct2_int8_fp16"))
            .expect("nested ct2 model");
        assert_eq!(found.name, "exp07_dpo_grpo");
        assert!(found.recommended);
        let _ = fs::remove_dir_all(root);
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
            history_model_label(r"D:\hf_cache\exported\exp07_dpo_grpo\ct2_int8_fp16"),
            "exp07_dpo_grpo"
        );
        assert_eq!(waking_engine_message("zh-CN"), "正在唤醒本机 RTX 4060 语音引擎…");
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
        settings.model_path = r"D:\models\exp07".into();
        assert!(should_start_managed_engine(&settings, false));
        settings.auto_start_engine = false;
        assert!(!should_start_managed_engine(&settings, false));
        settings.auto_start_engine = true;
        settings.asr_mode = "external".into();
        assert!(!should_start_managed_engine(&settings, false));
        let _ = fs::remove_dir_all(root);
    }
}
