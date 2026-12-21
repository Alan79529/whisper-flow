/** Mirrors `src-tauri/src/config.rs` `AppSettings` (serde field names). */
export interface AppSettings {
  locale: string;
  theme: string;
  hotkey: string;
  trigger_mode: string;
  auto_paste: boolean;
  restore_clipboard: boolean;
  clipboard_restore_ms: number;
  asr_server_url: string;
  asr_mode: string;
  model_path: string;
  repo_path: string;
  port: number;
  denoise: string;
  speaker_profile: string;
  kora_glossary_enabled: boolean;
  kora_server_url: string;
  custom_prompt: string;
  auto_start_engine: boolean;
}

/** Mirrors `src-tauri/src/config.rs` `HistoryItem`. */
export interface HistoryItem {
  id: string;
  created_at: string;
  text: string;
  edited_text: string;
  duration_ms: number;
  latency_ms: number;
  model: string;
  pasted: boolean;
  feedback_sent: boolean;
}

/** Mirrors `src-tauri/src/lib.rs` `StateSnapshot`. */
export interface StateSnapshot {
  state: string;
  text: string;
  error: string | null;
  elapsed_ms: number;
  pasted: boolean;
}

/** Mirrors `src-tauri/src/lib.rs` `LevelPayload`. */
export interface LevelPayload {
  level: number;
  bars: number[];
}

/** Mirrors `src-tauri/src/engine.rs` `DiscoveredModel`. */
export interface DiscoveredModel {
  path: string;
  name: string;
  recommended: boolean;
}

/** Mirrors `src-tauri/src/engine.rs` `DiscoverResult`. */
export interface DiscoverResult {
  models: DiscoveredModel[];
  repo_path: string;
  recommended_model: string | null;
}

/** Mirrors `src-tauri/src/engine.rs` `HealthStatus`. */
export interface HealthStatus {
  ok: boolean;
  status: number;
  error: string | null;
}

/** Mirrors `src-tauri/src/engine.rs` `EngineStatus`. */
export interface EngineStatus {
  running: boolean;
  pid: number | null;
  model_path: string | null;
  logs: string[];
  asr_mode: string;
}

export const APP_VERSION = "0.1.2";

export const DEFAULT_REPO_PATH =
  "D:\\VscodeProject\\Python\\Project\\whisper-cs-asr";

export const DEFAULT_SETTINGS: AppSettings = {
  locale: "zh-CN",
  theme: "system",
  hotkey: "Alt+Space",
  trigger_mode: "toggle",
  auto_paste: true,
  restore_clipboard: true,
  clipboard_restore_ms: 300,
  asr_server_url: "http://127.0.0.1:18000",
  asr_mode: "managed",
  model_path: "",
  repo_path: DEFAULT_REPO_PATH,
  port: 18000,
  denoise: "spectral",
  speaker_profile: "",
  kora_glossary_enabled: true,
  kora_server_url: "http://127.0.0.1:7788",
  custom_prompt: "",
  auto_start_engine: true,
};

export const IDLE_SNAPSHOT: StateSnapshot = {
  state: "idle",
  text: "",
  error: null,
  elapsed_ms: 0,
  pasted: false,
};

export const EMPTY_DISCOVER: DiscoverResult = {
  models: [],
  repo_path: DEFAULT_REPO_PATH,
  recommended_model: null,
};

export const IDLE_ENGINE: EngineStatus = {
  running: false,
  pid: null,
  model_path: null,
  logs: [],
  asr_mode: "managed",
};

export const DOWN_HEALTH: HealthStatus = {
  ok: false,
  status: 0,
  error: null,
};

export const HOTKEY_PRESETS = [
  "Alt+Space",
  "Ctrl+Shift+Space",
  "Alt+Q",
  "F9",
] as const;

export const WAVEFORM_BAR_COUNT = 14;
