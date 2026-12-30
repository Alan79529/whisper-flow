import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  DEFAULT_ISLAND_LAYOUT,
  DEFAULT_SETTINGS,
  DOWN_HEALTH,
  EMPTY_DISCOVER,
  EMPTY_GPU,
  EMPTY_HUB,
  IDLE_ENGINE,
  IDLE_SNAPSHOT,
  type AppSettings,
  type DiscoverResult,
  type DoctorReport,
  type DownloadProgress,
  type EngineStatus,
  type GpuInfo,
  type HealthStatus,
  type HistoryItem,
  type IslandLayoutPayload,
  type IslandMode,
  type LevelPayload,
  type ModelHubSnapshot,
  type SpeakerProfile,
  type StateSnapshot,
} from "../types";

export const EVENT_STATE = "whisperflow://state";
export const EVENT_LEVEL = "whisperflow://level";
export const EVENT_HISTORY = "whisperflow://history-updated";
export const EVENT_ENGINE = "whisperflow://engine";
export const EVENT_LOCALE = "whisperflow://locale";
export const EVENT_DOWNLOAD = "whisperflow://download-progress";
export const EVENT_ISLAND_MODE = "whisperflow://island-mode";

async function invokeSafe<T>(
  cmd: string,
  args: Record<string, unknown> | undefined,
  fallback: T,
): Promise<T> {
  try {
    return args === undefined
      ? await invoke<T>(cmd)
      : await invoke<T>(cmd, args);
  } catch {
    return fallback;
  }
}

export async function getSettings(): Promise<AppSettings> {
  return invokeSafe("get_settings", undefined, DEFAULT_SETTINGS);
}

export async function updateSettings(
  settings: AppSettings,
): Promise<AppSettings> {
  return invoke<AppSettings>("update_settings", { settings });
}

export async function getHistory(): Promise<HistoryItem[]> {
  return invokeSafe("get_history", undefined, []);
}

export async function clearHistory(): Promise<void> {
  await invokeSafe("clear_history", undefined, undefined);
}

export async function deleteHistoryItem(id: string): Promise<void> {
  await invokeSafe("delete_history_item", { id }, undefined);
}

export async function sendHistoryFeedback(
  id: string,
  correctedText?: string,
): Promise<void> {
  await invoke("send_history_feedback", {
    id,
    corrected_text: correctedText ?? null,
  });
}

export async function getDictationState(): Promise<StateSnapshot> {
  return invokeSafe("get_dictation_state", undefined, IDLE_SNAPSHOT);
}

export async function toggleDictation(): Promise<StateSnapshot> {
  return invokeSafe("toggle_dictation", undefined, IDLE_SNAPSHOT);
}

export async function cancelDictation(): Promise<StateSnapshot> {
  return invokeSafe("cancel_dictation", undefined, IDLE_SNAPSHOT);
}

export async function discoverVoiceEngine(): Promise<DiscoverResult> {
  return invokeSafe("discover_voice_engine", undefined, EMPTY_DISCOVER);
}

export async function getVoiceEngineStatus(): Promise<EngineStatus> {
  return invokeSafe("get_voice_engine_status", undefined, IDLE_ENGINE);
}

export async function startVoiceEngine(): Promise<EngineStatus> {
  return invoke("start_voice_engine");
}

export async function stopVoiceEngine(): Promise<EngineStatus> {
  return invokeSafe("stop_voice_engine", undefined, IDLE_ENGINE);
}

export async function checkAsrHealth(): Promise<HealthStatus> {
  return invokeSafe("check_asr_health", undefined, DOWN_HEALTH);
}

export async function checkKoraGlossary(): Promise<string> {
  return invoke("check_kora_glossary");
}

export async function pickFolder(): Promise<string | null> {
  return invokeSafe("pick_folder", undefined, null);
}

export async function copyToClipboard(text: string): Promise<void> {
  try {
    await invoke("copy_to_clipboard", { text });
  } catch {
    if (typeof navigator !== "undefined" && navigator.clipboard) {
      await navigator.clipboard.writeText(text);
    }
  }
}

export async function getGpuInfo(): Promise<GpuInfo> {
  return invokeSafe("get_gpu_info", undefined, EMPTY_GPU);
}

export async function fetchModelHub(): Promise<ModelHubSnapshot> {
  return invokeSafe("fetch_model_hub", undefined, EMPTY_HUB);
}

export async function downloadHubModel(modelId: string): Promise<string> {
  return invoke<string>("download_hub_model", { model_id: modelId });
}

export async function cancelModelDownload(): Promise<void> {
  await invoke("cancel_model_download");
}

export async function switchVoiceModel(
  modelPath: string,
  modelName?: string | null,
): Promise<HealthStatus> {
  return invoke<HealthStatus>("switch_voice_model", {
    model_path: modelPath,
    model_name: modelName ?? null,
  });
}

export async function syncKoraAsrEndpoint(): Promise<string> {
  return invoke<string>("sync_kora_asr_endpoint");
}

export async function getIslandLayout(): Promise<IslandLayoutPayload> {
  return invokeSafe("get_island_layout", undefined, DEFAULT_ISLAND_LAYOUT);
}

export async function setIslandMode(
  mode: IslandMode,
  immediate?: boolean,
): Promise<IslandLayoutPayload> {
  return invokeSafe(
    "set_island_mode",
    { mode, immediate: immediate ?? true },
    { ...DEFAULT_ISLAND_LAYOUT, mode },
  );
}

export async function snapIslandDock(
  dock?: "top" | "bottom",
): Promise<IslandLayoutPayload> {
  return invoke<IslandLayoutPayload>("snap_island_dock", {
    dock: dock ?? null,
  });
}

export async function startIslandDragging(): Promise<void> {
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().startDragging();
  } catch {
    // No-op in non-Tauri environments (unit tests / browser preview).
  }
}

export async function repasteHistoryText(text: string): Promise<boolean> {
  return invoke<boolean>("repaste_history_text", { text });
}

export async function listSpeakerProfiles(): Promise<SpeakerProfile[]> {
  return invokeSafe("list_speaker_profiles", undefined, []);
}

export async function enrollSpeakerProfile(
  name: string,
  durationSecs = 4,
): Promise<SpeakerProfile> {
  return invoke<SpeakerProfile>("enroll_speaker_profile", {
    name,
    duration_secs: durationSecs,
  });
}

export async function deleteSpeakerProfile(name: string): Promise<void> {
  await invoke("delete_speaker_profile", { name });
}

export async function runDoctor(skipSha256?: boolean): Promise<DoctorReport> {
  return invoke<DoctorReport>("run_doctor", {
    skip_sha256: skipSha256 ?? false,
  });
}

async function subscribe<T>(
  event: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  try {
    return await listen<T>(event, (e) => handler(e.payload));
  } catch {
    return () => undefined;
  }
}

export function onState(
  handler: (snapshot: StateSnapshot) => void,
): Promise<UnlistenFn> {
  return subscribe(EVENT_STATE, handler);
}

export function onLevel(
  handler: (payload: LevelPayload) => void,
): Promise<UnlistenFn> {
  return subscribe(EVENT_LEVEL, handler);
}

export function onHistoryUpdated(handler: () => void): Promise<UnlistenFn> {
  return subscribe(EVENT_HISTORY, () => handler());
}

export function onEngine(handler: () => void): Promise<UnlistenFn> {
  return subscribe(EVENT_ENGINE, () => handler());
}

export function onLocale(handler: (locale: string) => void): Promise<UnlistenFn> {
  return subscribe(EVENT_LOCALE, handler);
}

export function onDownloadProgress(
  handler: (payload: DownloadProgress) => void,
): Promise<UnlistenFn> {
  return subscribe(EVENT_DOWNLOAD, handler);
}

export function onIslandMode(
  handler: (payload: IslandLayoutPayload) => void,
): Promise<UnlistenFn> {
  return subscribe(EVENT_ISLAND_MODE, handler);
}
