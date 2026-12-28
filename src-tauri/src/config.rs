use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const DEFAULT_REPO_PATH: &str = r"D:\workspace\oss\whisper-cs-asr";
pub const DEFAULT_HUB_REPO_ID: &str = "xiaoli1234/whisper-cs-asr";
pub const HISTORY_CAP: usize = 100;
pub const AUDIO_CACHE_CAP: usize = 30;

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

    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    pub fn audio_cache_dir(&self) -> PathBuf {
        self.root.join("audio_cache")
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

fn default_language() -> String {
    "zh".into()
}

fn default_hub_repo_id() -> String {
    DEFAULT_HUB_REPO_ID.into()
}

fn default_preferred_mirror() -> String {
    "auto".into()
}

fn default_island_dock() -> String {
    "top".into()
}

pub fn normalize_island_dock(value: &str) -> String {
    if value.trim().eq_ignore_ascii_case("bottom") {
        "bottom".into()
    } else {
        "top".into()
    }
}

pub fn normalize_preferred_mirror(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "hf-mirror" | "hf-mirror.com" | "https://hf-mirror.com" => "hf-mirror".into(),
        "huggingface" | "huggingface.co" | "https://huggingface.co" => "huggingface".into(),
        _ => "auto".into(),
    }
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
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_true")]
    pub glossary_postprocess: bool,
    #[serde(default = "default_true")]
    pub feedback_hotwords_enabled: bool,
    #[serde(default = "default_true")]
    pub app_aware_context: bool,
    #[serde(default = "default_hub_repo_id")]
    pub hub_repo_id: String,
    #[serde(default = "default_preferred_mirror")]
    pub preferred_mirror: String,
    #[serde(default = "default_true")]
    pub retain_feedback_audio: bool,
    #[serde(default = "default_island_dock")]
    pub island_dock: String,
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
            language: default_language(),
            glossary_postprocess: default_true(),
            feedback_hotwords_enabled: default_true(),
            app_aware_context: default_true(),
            hub_repo_id: default_hub_repo_id(),
            preferred_mirror: default_preferred_mirror(),
            retain_feedback_audio: default_true(),
            island_dock: default_island_dock(),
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
        self.preferred_mirror = normalize_preferred_mirror(&self.preferred_mirror);
        if self.hub_repo_id.trim().is_empty() {
            self.hub_repo_id = default_hub_repo_id();
        }
        if self.language.trim().is_empty() {
            self.language = default_language();
        }
        self.island_dock = normalize_island_dock(&self.island_dock);
        self
    }
}

pub fn migrate_legacy_settings(settings: &mut AppSettings) -> bool {
    let mut changed = false;
    let repo = Path::new(settings.repo_path.trim());
    if !repo.is_dir() && Path::new(DEFAULT_REPO_PATH).is_dir() {
        settings.repo_path = DEFAULT_REPO_PATH.into();
        changed = true;
    }
    if settings.hub_repo_id.trim().is_empty() {
        settings.hub_repo_id = DEFAULT_HUB_REPO_ID.into();
        changed = true;
    }
    let normalized = normalize_preferred_mirror(&settings.preferred_mirror);
    if settings.preferred_mirror != normalized {
        settings.preferred_mirror = normalized;
        changed = true;
    }
    let dock = normalize_island_dock(&settings.island_dock);
    if settings.island_dock != dock {
        settings.island_dock = dock;
        changed = true;
    }
    changed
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_file: Option<String>,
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
            audio_file: None,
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

pub fn prune_audio_cache(paths: &Paths, items: &[HistoryItem]) {
    let mut allowed = HashSet::new();
    for item in items {
        if let Some(name) = item.audio_file.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if allowed.len() >= AUDIO_CACHE_CAP {
                break;
            }
            allowed.insert(name.to_string());
        }
    }
    let dir = paths.audio_cache_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !allowed.contains(name.as_ref()) {
            let _ = std::fs::remove_file(&path);
        }
    }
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
        assert_eq!(s.language, "zh");
        assert!(s.glossary_postprocess);
        assert!(s.feedback_hotwords_enabled);
        assert!(s.app_aware_context);
        assert_eq!(s.hub_repo_id, DEFAULT_HUB_REPO_ID);
        assert_eq!(s.preferred_mirror, "auto");
        assert!(s.retain_feedback_audio);
        assert_eq!(s.island_dock, "top");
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
        assert_eq!(loaded.language, "zh");
        assert!(loaded.glossary_postprocess);
        assert!(loaded.feedback_hotwords_enabled);
        assert!(loaded.app_aware_context);
        assert_eq!(loaded.hub_repo_id, DEFAULT_HUB_REPO_ID);
        assert_eq!(loaded.preferred_mirror, "auto");
        assert!(loaded.retain_feedback_audio);
        assert_eq!(loaded.island_dock, "top");
        let disabled: AppSettings =
            serde_json::from_str(r#"{"auto_start_engine":false}"#).unwrap();
        assert!(!disabled.auto_start_engine);
        assert_eq!(disabled.island_dock, "top");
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
            model_path: r"D:\models\v6-large-v3-pro".into(),
            language: "en".into(),
            preferred_mirror: "hf-mirror".into(),
            retain_feedback_audio: false,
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
                HistoryItem::new(format!("item-{i}"), i, i, "v6-large-v3-pro", false),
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

    #[test]
    fn paths_expose_models_and_audio_cache_dirs() {
        let paths = Paths::from_root(PathBuf::from(r"C:\WhisperFlow"));
        assert_eq!(paths.models_dir(), PathBuf::from(r"C:\WhisperFlow").join("models"));
        assert_eq!(
            paths.audio_cache_dir(),
            PathBuf::from(r"C:\WhisperFlow").join("audio_cache")
        );
    }

    #[test]
    fn prune_audio_cache_keeps_newest_thirty_and_ignores_missing_dir() {
        let root = scratch_dir();
        let paths = Paths::from_root(root.clone());
        prune_audio_cache(&paths, &[]);

        let cache = paths.audio_cache_dir();
        fs::create_dir_all(&cache).unwrap();
        let mut items = Vec::new();
        for i in 0..32 {
            let mut item = HistoryItem::new(format!("clip-{i}"), 1, 1, "v5-turbo-fast", false);
            let name = format!("{}.wav", item.id);
            fs::write(cache.join(&name), b"wav").unwrap();
            item.audio_file = Some(name);
            items.push(item);
        }
        fs::write(cache.join("orphan.wav"), b"old").unwrap();
        prune_audio_cache(&paths, &items);

        let remaining: Vec<_> = fs::read_dir(&cache)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining.len(), AUDIO_CACHE_CAP);
        assert!(!cache.join("orphan.wav").exists());
        for item in items.iter().take(AUDIO_CACHE_CAP) {
            let name = item.audio_file.as_deref().unwrap();
            assert!(cache.join(name).is_file(), "kept {name}");
        }
        for item in items.iter().skip(AUDIO_CACHE_CAP) {
            let name = item.audio_file.as_deref().unwrap();
            assert!(!cache.join(name).exists(), "pruned {name}");
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn migrate_legacy_settings_fills_hub_and_repo() {
        let mut settings = AppSettings {
            repo_path: r"D:\missing-legacy-whisper-repo".into(),
            hub_repo_id: "  ".into(),
            preferred_mirror: "HF-Mirror".into(),
            ..AppSettings::default()
        };
        let changed = migrate_legacy_settings(&mut settings);
        assert!(changed);
        assert_eq!(settings.hub_repo_id, DEFAULT_HUB_REPO_ID);
        assert_eq!(settings.preferred_mirror, "hf-mirror");
        if Path::new(DEFAULT_REPO_PATH).is_dir() {
            assert_eq!(settings.repo_path, DEFAULT_REPO_PATH);
        } else {
            assert_eq!(settings.repo_path, r"D:\missing-legacy-whisper-repo");
        }

        let mut unchanged = AppSettings::default();
        if Path::new(DEFAULT_REPO_PATH).is_dir() {
            unchanged.repo_path = DEFAULT_REPO_PATH.into();
        } else {
            let root = scratch_dir();
            unchanged.repo_path = root.to_string_lossy().into_owned();
            assert!(!migrate_legacy_settings(&mut unchanged));
            let _ = fs::remove_dir_all(root);
            return;
        }
        assert!(!migrate_legacy_settings(&mut unchanged));
    }

    #[test]
    fn preferred_mirror_normalizes_on_persist() {
        let settings = AppSettings {
            preferred_mirror: "huggingface.co".into(),
            hub_repo_id: String::new(),
            language: String::new(),
            ..AppSettings::default()
        }
        .synced_for_persist();
        assert_eq!(settings.preferred_mirror, "huggingface");
        assert_eq!(settings.hub_repo_id, DEFAULT_HUB_REPO_ID);
        assert_eq!(settings.language, "zh");
        assert_eq!(normalize_preferred_mirror("nope"), "auto");
    }

    #[test]
    fn island_dock_defaults_and_normalizes() {
        assert_eq!(AppSettings::default().island_dock, "top");
        assert_eq!(normalize_island_dock("bottom"), "bottom");
        assert_eq!(normalize_island_dock(" BOTTOM "), "bottom");
        assert_eq!(normalize_island_dock("top"), "top");
        assert_eq!(normalize_island_dock("left"), "top");
        assert_eq!(normalize_island_dock(""), "top");

        let missing: AppSettings = serde_json::from_str(r#"{"locale":"zh-CN"}"#).unwrap();
        assert_eq!(missing.island_dock, "top");

        let persisted = AppSettings {
            island_dock: " Bottom ".into(),
            ..AppSettings::default()
        }
        .synced_for_persist();
        assert_eq!(persisted.island_dock, "bottom");

        let mut migrated = AppSettings {
            island_dock: "LEFT".into(),
            repo_path: DEFAULT_REPO_PATH.into(),
            ..AppSettings::default()
        };
        if !Path::new(DEFAULT_REPO_PATH).is_dir() {
            let root = scratch_dir();
            migrated.repo_path = root.to_string_lossy().into_owned();
            assert!(migrate_legacy_settings(&mut migrated));
            assert_eq!(migrated.island_dock, "top");
            let _ = fs::remove_dir_all(root);
        } else {
            assert!(migrate_legacy_settings(&mut migrated));
            assert_eq!(migrated.island_dock, "top");
        }
    }

    #[test]
    fn history_item_skips_missing_audio_file() {
        let item = HistoryItem::new("hello", 1, 1, "v6-large-v3-pro", true);
        let json = serde_json::to_value(&item).unwrap();
        assert!(json.get("audio_file").is_none());
        let loaded: HistoryItem = serde_json::from_str(
            r#"{
                "id":"1",
                "created_at":"2026-01-01T00:00:00Z",
                "text":"hi",
                "duration_ms":1,
                "latency_ms":1,
                "pasted":false
            }"#,
        )
        .unwrap();
        assert!(loaded.audio_file.is_none());
    }
}
