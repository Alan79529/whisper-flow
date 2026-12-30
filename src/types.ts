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
  language: string;
  glossary_postprocess: boolean;
  feedback_hotwords_enabled: boolean;
  app_aware_context: boolean;
  hub_repo_id: string;
  preferred_mirror: string;
  retain_feedback_audio: boolean;
  island_dock: string;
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
  audio_file?: string | null;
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

/** Mirrors `src-tauri/src/models.rs` `GpuInfo`. */
export interface GpuInfo {
  available: boolean;
  name: string | null;
  vram_mb: number | null;
  recommended_model_id: string;
}

/** Mirrors `src-tauri/src/models.rs` `HubFileSpec`. */
export interface HubFileSpec {
  name: string;
  size_bytes: number;
  sha256: string;
}

/** Mirrors `src-tauri/src/models.rs` `HubModelCard`. */
export interface HubModelCard {
  id: string;
  display_name: string;
  tier: string;
  base_model: string;
  decoder_layers: number;
  quantization: string;
  path_in_repo: string;
  min_vram_gb: number;
  recommended_vram_gb: number;
  size_mb: number | null;
  notes: string;
  files: HubFileSpec[];
  installed: boolean;
  local_path: string | null;
  recommended: boolean;
  active: boolean;
}

/** Mirrors `src-tauri/src/models.rs` `ModelHubSnapshot`. */
export interface ModelHubSnapshot {
  repo_id: string;
  updated_at: string;
  default_model: string;
  mirrors: string[];
  models: HubModelCard[];
  gpu: GpuInfo;
  offline_fallback: boolean;
}

/** Mirrors `src-tauri/src/models.rs` `DownloadProgress`. */
export interface DownloadProgress {
  model_id: string;
  file_name: string;
  file_index: number;
  file_count: number;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  mirror: string;
  stage: string;
  message: string | null;
}

/** Mirrors `src-tauri/src/models.rs` `DiscoveredModel`. */
export interface DiscoveredModel {
  path: string;
  name: string;
  tier: string;
  size_mb: number;
  recommended: boolean;
}

/** Mirrors `src-tauri/src/models.rs` `DiscoverResult`. */
export interface DiscoverResult {
  models: DiscoveredModel[];
  repo_path: string;
  recommended_model: string | null;
}

/** Mirrors `src-tauri/src/engine.rs` `HealthStatus`. */
export interface HealthStatus {
  ok: boolean;
  status: number;
  model: string | null;
  model_path: string | null;
  device: string | null;
  compute_type: string | null;
  vram_mb: number | null;
  cold_start_sec: number | null;
  speaker_encoder: string | null;
  error: string | null;
}

/** Mirrors `src-tauri/src/engine.rs` `EngineStatus`. */
export interface EngineStatus {
  running: boolean;
  managed_by_self: boolean;
  shared_instance: boolean;
  pid: number | null;
  model_path: string | null;
  logs: string[];
  asr_mode: string;
}

/** Mirrors `src-tauri/src/lib.rs` `IslandMode`. */
export type IslandMode = "idle" | "active" | "toast" | "expanded";

/** Mirrors `src-tauri/src/lib.rs` `IslandLayoutPayload`. */
export interface IslandLayoutPayload {
  mode: IslandMode;
  dock: "top" | "bottom" | string;
}

/** Mirrors `src-tauri/src/engine.rs` `SpeakerProfile`. */
export interface SpeakerProfile {
  name: string;
  encoder: string | null;
  num_clips: number | null;
  total_duration_sec: number | null;
  created_at: string | null;
}

/** Mirrors `src-tauri/src/doctor.rs` `DoctorStatus`. */
export type DoctorStatus = "pass" | "warn" | "fail";

/** Mirrors `src-tauri/src/doctor.rs` `DoctorCheck`. */
export interface DoctorCheck {
  id: string;
  status: DoctorStatus;
  title: string;
  summary: string;
  hint: string | null;
}

/** Mirrors `src-tauri/src/doctor.rs` `DoctorReport`. */
export interface DoctorReport {
  version: string;
  locale: string;
  generated_at: string;
  overall: DoctorStatus;
  pass_count: number;
  warn_count: number;
  fail_count: number;
  checks: DoctorCheck[];
}

export type Banner = { kind: "error" | "info"; text: string };

export const APP_VERSION = "0.2.0";

export const DEFAULT_REPO_PATH = "D:\\workspace\\oss\\whisper-cs-asr";

export const DEFAULT_HUB_REPO_ID = "xiaoli1234/whisper-cs-asr";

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
  language: "zh",
  glossary_postprocess: true,
  feedback_hotwords_enabled: true,
  app_aware_context: true,
  hub_repo_id: DEFAULT_HUB_REPO_ID,
  preferred_mirror: "auto",
  retain_feedback_audio: true,
  island_dock: "top",
};

export const IDLE_SNAPSHOT: StateSnapshot = {
  state: "idle",
  text: "",
  error: null,
  elapsed_ms: 0,
  pasted: false,
};

export const DEFAULT_ISLAND_LAYOUT: IslandLayoutPayload = {
  mode: "idle",
  dock: "top",
};

export const EMPTY_GPU: GpuInfo = {
  available: false,
  name: null,
  vram_mb: null,
  recommended_model_id: "v5-turbo-fast",
};

export const EMPTY_HUB: ModelHubSnapshot = {
  repo_id: DEFAULT_HUB_REPO_ID,
  updated_at: "",
  default_model: "v6-large-v3-pro",
  mirrors: ["https://huggingface.co", "https://hf-mirror.com"],
  models: [],
  gpu: EMPTY_GPU,
  offline_fallback: false,
};

export const EMPTY_DISCOVER: DiscoverResult = {
  models: [],
  repo_path: DEFAULT_REPO_PATH,
  recommended_model: null,
};

export const IDLE_ENGINE: EngineStatus = {
  running: false,
  managed_by_self: false,
  shared_instance: false,
  pid: null,
  model_path: null,
  logs: [],
  asr_mode: "managed",
};

export const DOWN_HEALTH: HealthStatus = {
  ok: false,
  status: 0,
  model: null,
  model_path: null,
  device: null,
  compute_type: null,
  vram_mb: null,
  cold_start_sec: null,
  speaker_encoder: null,
  error: null,
};

export const HOTKEY_PRESETS = [
  "Alt+Space",
  "Ctrl+Shift+Space",
  "Alt+Q",
  "F9",
] as const;

export const WAVEFORM_BAR_COUNT = 14;
