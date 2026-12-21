use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_REPO_PATH: &str = r"D:\VscodeProject\Python\Project\whisper-cs-asr";
pub const HISTORY_CAP: usize = 100;

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn from_root(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn history_file(&self) -> PathBuf {
        self.root.join("history.json")
    }
}

pub fn app_data_dir() -> PathBuf {
    app_data_dir_with(|key| std::env::var(key).ok())
}

pub fn app_data_dir_with(mut getenv: impl FnMut(&str) -> Option<String>) -> PathBuf {
    if let Some(local) = nonempty(getenv("LOCALAPPDATA")) {
        return PathBuf::from(local).join("WhisperFlow");
    }
    if let Some(tmp) = nonempty(getenv("TEMP")).or_else(|| nonempty(getenv("TMP"))) {
        return PathBuf::from(tmp).join("WhisperFlow");
    }
    if let Some(home) = nonempty(getenv("USERPROFILE")).or_else(|| nonempty(getenv("HOME"))) {
        return PathBuf::from(home).join("WhisperFlow");
    }
    std::env::temp_dir().join("WhisperFlow")
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.trim().is_empty())
}

pub fn default_paths() -> Paths {
    Paths::from_root(app_data_dir())
}

fn default_true() -> bool {
    true
}

fn default_clipboard_restore_ms() -> u64 {
    300
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub locale: String,
    pub theme: String,
    pub hotkey: String,
    pub trigger_mode: String,
    pub auto_paste: bool,
    pub restore_clipboard: bool,
    #[serde(default = "default_clipboard_restore_ms")]
    pub clipboard_restore_ms: u64,
    pub asr_server_url: String,
    pub asr_mode: String,
    pub model_path: String,
    pub repo_path: String,
    pub port: u16,
    pub denoise: String,
    pub speaker_profile: String,
    pub kora_glossary_enabled: bool,
    pub kora_server_url: String,
    pub custom_prompt: String,
    #[serde(default = "default_true")]
    pub auto_start_engine: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            locale: "zh-CN".into(),
            theme: "system".into(),
            hotkey: "Alt+Space".into(),
            trigger_mode: "toggle".into(),
            auto_paste: true,
            restore_clipboard: true,
            clipboard_restore_ms: default_clipboard_restore_ms(),
            asr_server_url: "http://127.0.0.1:18000".into(),
            asr_mode: "managed".into(),
            model_path: String::new(),
            repo_path: DEFAULT_REPO_PATH.into(),
            port: 18000,
            denoise: "spectral".into(),
            speaker_profile: String::new(),
            kora_glossary_enabled: true,
            kora_server_url: "http://127.0.0.1:7788".into(),
            custom_prompt: String::new(),
            auto_start_engine: default_true(),
        }
    }
}

impl AppSettings {
    pub fn load(paths: &Paths) -> Self {
        match std::fs::read_to_string(paths.settings_file()) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, paths: &Paths) -> Result<(), String> {
        std::fs::create_dir_all(&paths.root).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(&paths.settings_file(), json.as_bytes())
    }

    pub fn asr_url(&self) -> String {
        if self.asr_mode == "managed" {
            format!("http://127.0.0.1:{}", self.port)
        } else {
            self.asr_server_url.trim().trim_end_matches('/').to_string()
        }
    }

    pub fn synced_for_persist(mut self) -> Self {
        if self.asr_mode == "managed" {
            self.asr_server_url = format!("http://127.0.0.1:{}", self.port);
        }
        self.clipboard_restore_ms = self.clipboard_restore_ms.clamp(50, 2_000);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryItem {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub text: String,
    #[serde(default)]
    pub edited_text: String,
    pub duration_ms: u64,
    pub latency_ms: u64,
    #[serde(default)]
    pub model: String,
    pub pasted: bool,
    #[serde(default)]
    pub feedback_sent: bool,
}

impl HistoryItem {
    pub fn new(
        text: impl Into<String>,
        duration_ms: u64,
        latency_ms: u64,
        model: impl Into<String>,
        pasted: bool,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: Utc::now(),
            text: text.into(),
            edited_text: String::new(),
            duration_ms,
            latency_ms,
            model: model.into(),
            pasted,
            feedback_sent: false,
        }
    }
}

pub fn load_history(paths: &Paths) -> Vec<HistoryItem> {
    match std::fs::read_to_string(paths.history_file()) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_history(paths: &Paths, items: &[HistoryItem]) -> Result<(), String> {
    std::fs::create_dir_all(&paths.root).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(items).map_err(|e| e.to_string())?;
    write_atomic(&paths.history_file(), json.as_bytes())
}

pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, contents).map_err(|e| e.to_string())?;
    if let Err(error) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).map_err(|rename_err| {
            format!("atomic write failed ({error}); replace failed: {rename_err}")
        })?;
    }
    Ok(())
}

pub fn push_history(items: &mut Vec<HistoryItem>, item: HistoryItem) {
    items.insert(0, item);
    items.truncate(HISTORY_CAP);
}

pub fn delete_history_item(items: &mut Vec<HistoryItem>, id: &str) -> bool {
    let before = items.len();
    items.retain(|item| item.id != id);
    items.len() != before
}

pub fn ensure_dir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wf-config-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_settings_match_spec() {
        let s = AppSettings::default();
        assert_eq!(s.locale, "zh-CN");
        assert_eq!(s.theme, "system");
        assert_eq!(s.hotkey, "Alt+Space");
        assert_eq!(s.trigger_mode, "toggle");
        assert!(s.auto_paste);
        assert!(s.restore_clipboard);
        assert_eq!(s.clipboard_restore_ms, 300);
        assert_eq!(s.asr_server_url, "http://127.0.0.1:18000");
        assert_eq!(s.asr_mode, "managed");
        assert_eq!(s.repo_path, DEFAULT_REPO_PATH);
        assert_eq!(s.port, 18000);
        assert_eq!(s.denoise, "spectral");
        assert_eq!(s.speaker_profile, "");
        assert!(s.kora_glossary_enabled);
        assert_eq!(s.kora_server_url, "http://127.0.0.1:7788");
        assert_eq!(s.custom_prompt, "");
        assert!(s.auto_start_engine);
    }

    #[test]
    fn missing_auto_start_engine_field_defaults_true() {
        let json = r#"{
            "locale":"zh-CN",
            "theme":"system",
            "hotkey":"Alt+Space",
            "trigger_mode":"toggle",
            "auto_paste":true,
            "restore_clipboard":true,
            "asr_server_url":"http://127.0.0.1:18000",
            "asr_mode":"managed",
            "model_path":"",
            "repo_path":"D:\\repo",
            "port":18000,
            "denoise":"spectral",
            "speaker_profile":"",
            "kora_glossary_enabled":true,
            "kora_server_url":"http://127.0.0.1:7788",
            "custom_prompt":""
        }"#;
        let loaded: AppSettings = serde_json::from_str(json).unwrap();
        assert!(loaded.auto_start_engine);
        assert_eq!(loaded.clipboard_restore_ms, 300);
        let disabled: AppSettings =
            serde_json::from_str(r#"{"auto_start_engine":false}"#).unwrap();
        assert!(!disabled.auto_start_engine);
    }

    #[test]
    fn settings_roundtrip_on_disk() {
        let root = scratch_dir();
        let paths = Paths::from_root(root.clone());
        let settings = AppSettings {
            locale: "en".into(),
            theme: "dark".into(),
            trigger_mode: "push_to_talk".into(),
            hotkey: "Ctrl+Space".into(),
            model_path: r"D:\models\exp07".into(),
            ..AppSettings::default()
        };
        settings.save(&paths).unwrap();

        let loaded = AppSettings::load(&paths);
        assert_eq!(loaded, settings);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn missing_settings_file_returns_defaults() {
        let root = scratch_dir();
        let paths = Paths::from_root(root.clone());
        let loaded = AppSettings::load(&paths);
        assert_eq!(loaded, AppSettings::default());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn corrupt_settings_file_returns_defaults() {
        let root = scratch_dir();
        let paths = Paths::from_root(root.clone());
        fs::write(paths.settings_file(), "{not-json").unwrap();
        let loaded = AppSettings::load(&paths);
        assert_eq!(loaded, AppSettings::default());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn history_is_capped_at_100_and_persists() {
        let root = scratch_dir();
        let paths = Paths::from_root(root.clone());
        let mut items = Vec::new();
        for i in 0..105 {
            push_history(
                &mut items,
                HistoryItem::new(format!("item-{i}"), i, i, "exp07_dpo_grpo", false),
            );
        }
        assert_eq!(items.len(), 100);
        assert_eq!(items[0].text, "item-104");
        assert_eq!(items[99].text, "item-5");
        save_history(&paths, &items).unwrap();
        let loaded = load_history(&paths);
        assert_eq!(loaded.len(), 100);
        assert_eq!(loaded[0].text, "item-104");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn delete_history_item_removes_matching_id() {
        let mut items = vec![
            HistoryItem::new("a", 1, 1, "m", false),
            HistoryItem::new("b", 1, 1, "m", false),
        ];
        let id = items[0].id.clone();
        assert!(delete_history_item(&mut items, &id));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "b");
        assert!(!delete_history_item(&mut items, "missing"));
    }

    #[test]
    fn app_data_dir_prefers_localappdata() {
        let path = app_data_dir_with(|key| match key {
            "LOCALAPPDATA" => Some(r"C:\Users\LEE\AppData\Local".into()),
            _ => None,
        });
        assert_eq!(
            path,
            PathBuf::from(r"C:\Users\LEE\AppData\Local").join("WhisperFlow")
        );
    }

    #[test]
    fn managed_asr_url_follows_port() {
        let settings = AppSettings {
            asr_mode: "managed".into(),
            port: 18001,
            asr_server_url: "http://127.0.0.1:18000".into(),
            ..AppSettings::default()
        };
        assert_eq!(settings.asr_url(), "http://127.0.0.1:18001");
        let external = AppSettings {
            asr_mode: "external".into(),
            asr_server_url: "http://127.0.0.1:9000/".into(),
            ..AppSettings::default()
        };
        assert_eq!(external.asr_url(), "http://127.0.0.1:9000");
    }

    #[test]
    fn write_atomic_replaces_existing_file() {
        let root = scratch_dir();
        let path = root.join("settings.json");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn app_data_dir_falls_back_to_temp_then_home() {
        let temp_path = app_data_dir_with(|key| match key {
            "TEMP" => Some(r"C:\Temp".into()),
            _ => None,
        });
        assert_eq!(temp_path, PathBuf::from(r"C:\Temp").join("WhisperFlow"));

        let home_path = app_data_dir_with(|key| match key {
            "USERPROFILE" => Some(r"C:\Users\LEE".into()),
            _ => None,
        });
        assert_eq!(
            home_path,
            PathBuf::from(r"C:\Users\LEE").join("WhisperFlow")
        );
    }
}
