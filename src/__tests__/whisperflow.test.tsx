import { fireEvent, act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import App from "../App";
import * as tauriApi from "../api/tauri";
import {
  EVENT_DOWNLOAD,
  EVENT_ENGINE,
  EVENT_ISLAND_MODE,
  EVENT_LEVEL,
  EVENT_STATE,
} from "../api/tauri";
import { dictionaries } from "../i18n";
import {
  correctionDraft,
  formatEngineError,
  formatSizeMb,
  formatVram,
  padBars,
} from "../lib/format";
import {
  DEFAULT_HUB_REPO_ID,
  DEFAULT_SETTINGS,
  WAVEFORM_BAR_COUNT,
  type AppSettings,
  type HistoryItem,
  type HubModelCard,
  type IslandMode,
  type SpeakerProfile,
} from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

type EventHandler = (event: { payload: unknown }) => void;

const invokeMock = vi.mocked(invoke);
const listenMock = vi.mocked(listen);

const V6_PATH = "D:\\hf_cache\\exported\\v6\\v6-large-v3-pro";
const V5_PATH = "D:\\hf_cache\\exported\\v5\\v5-turbo-fast";

const historyItem: HistoryItem = {
  id: "hist-1",
  created_at: "2026-12-16T01:00:00.000Z",
  text: "原始转写 Multi-UAV。第二句补充内容",
  edited_text: "",
  duration_ms: 4100,
  latency_ms: 410,
  model: "v6-large-v3-pro",
  pasted: true,
  feedback_sent: false,
  audio_file: "hist-1.wav",
};

function hubCard(
  partial: Partial<HubModelCard> & Pick<HubModelCard, "id" | "display_name">,
): HubModelCard {
  return {
    tier: "pro",
    base_model: "openai/whisper-large-v3",
    decoder_layers: 32,
    quantization: "int8_float16",
    path_in_repo: "models/v6",
    min_vram_gb: 3,
    recommended_vram_gb: 6,
    size_mb: 1484.2,
    notes: "32-layer flagship",
    files: [],
    installed: false,
    local_path: null,
    recommended: false,
    active: false,
    ...partial,
  };
}

function createHarness(options?: {
  engineRunning?: boolean;
  healthOk?: boolean;
  shared?: boolean;
  installed?: boolean;
  modelPath?: string;
  islandMode?: IslandMode;
  dock?: "top" | "bottom";
  speakerProfile?: string;
  speakers?: SpeakerProfile[];
  initialState?: "idle" | "recording";
}) {
  const settings: AppSettings = {
    ...DEFAULT_SETTINGS,
    model_path: options?.modelPath ?? (options?.installed === false ? "" : V6_PATH),
    island_dock: options?.dock ?? "top",
    speaker_profile: options?.speakerProfile ?? "",
  };
  const history: HistoryItem[] = [{ ...historyItem }];
  let speakers: SpeakerProfile[] = options?.speakers ?? [
    {
      name: "owner",
      encoder: "cam++",
      num_clips: 1,
      total_duration_sec: 4.0,
      created_at: "2026-12-20T00:00:00Z",
    },
  ];
  let engineRunning = options?.engineRunning ?? false;
  let healthOk = options?.healthOk ?? false;
  let islandMode: IslandMode = options?.islandMode ?? "idle";
  let dock: "top" | "bottom" = options?.dock ?? "top";
  const shared = options?.shared ?? false;
  const installed = options?.installed ?? true;
  const listeners: Record<string, EventHandler> = {};
  let downloadGate: {
    resolve: (value: string) => void;
    reject: (reason?: unknown) => void;
  } | null = null;

  const hubModels = (): HubModelCard[] => [
    hubCard({
      id: "v6-large-v3-pro",
      display_name: "Whisper-CS v6 Large-v3 (pro)",
      installed,
      local_path: installed ? V6_PATH : null,
      recommended: true,
      active: settings.model_path === V6_PATH,
    }),
    hubCard({
      id: "v5-turbo-fast",
      display_name: "Whisper-CS v5 Turbo (fast)",
      tier: "fast",
      decoder_layers: 4,
      size_mb: 781.1,
      recommended_vram_gb: 4,
      notes: "4-layer fast flagship",
      installed,
      local_path: installed ? V5_PATH : null,
      recommended: false,
      active: settings.model_path === V5_PATH,
    }),
    hubCard({
      id: "exp07-experimental-dpo",
      display_name: "Experimental DPO Checkpoint",
      tier: "specialist",
      installed: true,
      local_path: "D:\\models\\exp07",
    }),
  ];

  invokeMock.mockImplementation(async (cmd: string, args?: object) => {
    const payload = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "get_settings":
        return { ...settings };
      case "update_settings": {
        Object.assign(settings, payload.settings ?? {});
        if (settings.island_dock === "bottom" || settings.island_dock === "top") {
          dock = settings.island_dock;
        }
        return { ...settings };
      }
      case "get_island_layout":
        return { mode: islandMode, dock };
      case "set_island_mode": {
        islandMode = String(payload.mode ?? "idle") as IslandMode;
        return { mode: islandMode, dock };
      }
      case "snap_island_dock": {
        dock = payload.dock === "bottom" ? "bottom" : "top";
        settings.island_dock = dock;
        return { mode: islandMode, dock };
      }
      case "get_history":
        return history.map((item) => ({ ...item }));
      case "clear_history":
        history.length = 0;
        return undefined;
      case "delete_history_item": {
        const idx = history.findIndex((row) => row.id === payload.id);
        if (idx >= 0) history.splice(idx, 1);
        return undefined;
      }
      case "send_history_feedback": {
        const item = history.find((row) => row.id === payload.id);
        if (item) {
          item.edited_text = String(payload.corrected_text ?? "");
          item.feedback_sent = true;
        }
        return undefined;
      }
      case "repaste_history_text":
        islandMode = "idle";
        return true;
      case "get_dictation_state":
        return {
          state: options?.initialState ?? "idle",
          text: "",
          error: null,
          elapsed_ms: options?.initialState === "recording" ? 4000 : 0,
          pasted: false,
        };
      case "toggle_dictation":
        return {
          state: "recording",
          text: "",
          error: null,
          elapsed_ms: 0,
          pasted: false,
        };
      case "cancel_dictation":
        return {
          state: "idle",
          text: "",
          error: null,
          elapsed_ms: 0,
          pasted: false,
        };
      case "fetch_model_hub":
        return {
          repo_id: DEFAULT_HUB_REPO_ID,
          updated_at: "2026-12-25",
          default_model: "v6-large-v3-pro",
          mirrors: ["https://huggingface.co", "https://hf-mirror.com"],
          models: hubModels(),
          gpu: {
            available: true,
            name: "NVIDIA Test GPU",
            vram_mb: 8188,
            recommended_model_id: "v6-large-v3-pro",
          },
          offline_fallback: false,
        };
      case "download_hub_model":
        return await new Promise<string>((resolve, reject) => {
          downloadGate = { resolve, reject };
        });
      case "cancel_model_download":
        downloadGate?.reject("Download cancelled");
        downloadGate = null;
        return undefined;
      case "switch_voice_model": {
        settings.model_path = String(payload.model_path ?? settings.model_path);
        healthOk = true;
        engineRunning = true;
        return {
          ok: true,
          status: 200,
          model: settings.model_path.includes("v5") ? "v5-turbo-fast" : "v6-large-v3-pro",
          model_path: settings.model_path,
          device: "cuda",
          compute_type: "int8_float16",
          vram_mb: 2048,
          cold_start_sec: 1.1,
          speaker_encoder: "cam++",
          error: null,
        };
      }
      case "sync_kora_asr_endpoint":
        return "http://127.0.0.1:18000";
      case "list_speaker_profiles":
        return speakers.map((item) => ({ ...item }));
      case "enroll_speaker_profile": {
        const name = String(payload.name ?? "owner");
        const created: SpeakerProfile = {
          name,
          encoder: "cam++",
          num_clips: 1,
          total_duration_sec: 4.0,
          created_at: "2026-12-28T00:00:00Z",
        };
        speakers = [...speakers.filter((item) => item.name !== name), created];
        settings.speaker_profile = name;
        return created;
      }
      case "delete_speaker_profile": {
        const name = String(payload.name ?? "");
        speakers = speakers.filter((item) => item.name !== name);
        if (settings.speaker_profile === name) settings.speaker_profile = "";
        return undefined;
      }
      case "get_voice_engine_status":
      case "stop_voice_engine":
        engineRunning = cmd === "get_voice_engine_status" ? engineRunning : false;
        return {
          running: engineRunning || (shared && healthOk),
          managed_by_self: engineRunning && !shared,
          shared_instance: shared && healthOk,
          pid: engineRunning && !shared ? 4242 : null,
          model_path: settings.model_path || null,
          logs: engineRunning ? ["whisper-cs-asr listening on 18000"] : [],
          asr_mode: settings.asr_mode,
        };
      case "start_voice_engine":
        engineRunning = true;
        healthOk = true;
        return {
          running: true,
          managed_by_self: true,
          shared_instance: false,
          pid: 4242,
          model_path: settings.model_path,
          logs: ["whisper-cs-asr listening on 18000"],
          asr_mode: settings.asr_mode,
        };
      case "check_asr_health":
        return {
          ok: healthOk,
          status: healthOk ? 200 : 0,
          model: healthOk
            ? settings.model_path.includes("v5")
              ? "v5-turbo-fast"
              : "v6-large-v3-pro"
            : null,
          model_path: healthOk ? settings.model_path : null,
          device: healthOk ? "cuda" : null,
          compute_type: healthOk ? "int8_float16" : null,
          vram_mb: healthOk ? 2048 : null,
          cold_start_sec: healthOk ? 1.2 : null,
          speaker_encoder: healthOk ? "cam++" : null,
          error: null,
        };
      case "check_kora_glossary":
        return "Multi-UAV, MEC, MAPPO";
      case "pick_folder":
        return V6_PATH;
      case "copy_to_clipboard":
        return undefined;
      default:
        throw new Error(`unexpected command ${cmd}`);
    }
  });

  listenMock.mockImplementation(async (event, handler) => {
    listeners[String(event)] = handler as EventHandler;
    return () => {
      delete listeners[String(event)];
    };
  });

  return {
    settings,
    history,
    listeners,
    setHealthOk: (value: boolean) => {
      healthOk = value;
    },
  };
}

describe("WhisperFlow Apple HIG Dynamic Island", () => {
  beforeEach(() => {
    createHarness({ engineRunning: true, healthOk: true });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it("boots into the quiet 156x36 Idle capsule and morphs through Active, Done Toast, and Error", async () => {
    const harness = createHarness({
      engineRunning: true,
      healthOk: true,
      speakerProfile: "owner",
    });
    render(<App />);

    const island = await screen.findByTestId("whisperflow-island");
    expect(island).toHaveAttribute("data-mode", "idle");
    expect(island.className).toContain("w-[156px]");
    expect(island.className).toContain("h-[36px]");
    expect(screen.getByTestId("island-tier-badge")).toHaveTextContent("v6");

    await waitFor(() => {
      expect(harness.listeners[EVENT_STATE]).toBeTypeOf("function");
      expect(harness.listeners[EVENT_LEVEL]).toBeTypeOf("function");
    });

    act(() => {
      harness.listeners[EVENT_STATE]?.({
        payload: {
          state: "recording",
          text: "",
          error: null,
          elapsed_ms: 4000,
          pasted: false,
        },
      });
      harness.listeners[EVENT_LEVEL]?.({
        payload: {
          level: 0.85,
          bars: Array.from({ length: 14 }, () => 0.9),
        },
      });
    });

    expect(island).toHaveAttribute("data-mode", "active");
    expect(island.className).toContain("w-[320px]");
    expect(island.className).toContain("h-[56px]");
    expect(screen.getAllByTestId("waveform-bar")).toHaveLength(14);
    expect(screen.getByTestId("active-speaker-badge")).toHaveTextContent("owner");
    expect(screen.getByText("00:04")).toBeInTheDocument();

    act(() => {
      harness.listeners[EVENT_STATE]?.({
        payload: {
          state: "transcribing",
          text: "正在唤醒本地语音引擎…",
          error: null,
          elapsed_ms: 4100,
          pasted: false,
        },
      });
    });
    expect(await screen.findByText("正在唤醒本地语音引擎…")).toBeInTheDocument();

    act(() => {
      harness.listeners[EVENT_STATE]?.({
        payload: {
          state: "done",
          text: "第一句摘要完成。第二句会被截断隐藏。",
          error: null,
          elapsed_ms: 4100,
          pasted: true,
        },
      });
    });
    expect(island).toHaveAttribute("data-mode", "toast");
    expect(await screen.findByText("✓ 已粘贴")).toBeInTheDocument();
    expect(screen.getByText("第一句摘要完成。")).toBeInTheDocument();

    act(() => {
      harness.listeners[EVENT_STATE]?.({
        payload: {
          state: "error",
          text: "",
          error: "error sending request for url (http://127.0.0.1:18000/v1/audio/transcriptions)",
          elapsed_ms: 0,
          pasted: false,
        },
      });
    });
    expect(await screen.findByText(/无法连接本地语音引擎/)).toBeInTheDocument();
    expect(screen.queryByText(/error sending request/)).not.toBeInTheDocument();
  });

  it("expands on click, collapses on Escape and external blur events", async () => {
    const user = userEvent.setup();
    const harness = createHarness({ engineRunning: true, healthOk: true });
    render(<App />);

    await user.click(await screen.findByTestId("island-idle-capsule"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_island_mode", {
        mode: "expanded",
        immediate: true,
      });
    });
    const island = screen.getByTestId("whisperflow-island");
    expect(island).toHaveAttribute("data-mode", "expanded");
    expect(island.className).toContain("w-[380px]");
    expect(island.className).toContain("h-[440px]");

    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_island_mode", {
        mode: "idle",
        immediate: false,
      });
    });
    expect(island).toHaveAttribute("data-mode", "idle");

    act(() => {
      harness.listeners[EVENT_ISLAND_MODE]?.({
        payload: { mode: "expanded", dock: "bottom" },
      });
    });
    expect(island).toHaveAttribute("data-mode", "expanded");
    expect(screen.getByTestId("whisperflow-island-viewport")).toHaveAttribute(
      "data-dock",
      "bottom",
    );
  });

  it("shows ONLY dual flagship models (v6 Pro & v5 Fast), hides experimental weights, and hot-switches", async () => {
    const user = userEvent.setup();
    createHarness({
      engineRunning: true,
      healthOk: true,
      modelPath: V5_PATH,
      islandMode: "expanded",
    });
    render(<App />);

    const grid = await screen.findByTestId("flagship-model-grid");
    expect(within(grid).getByText("v6 Pro")).toBeInTheDocument();
    expect(within(grid).getByText("v5 Fast")).toBeInTheDocument();
    expect(screen.queryByText(/Experimental DPO/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/exp07/i)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "切换模型 v6 Pro" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("switch_voice_model", {
        model_path: V6_PATH,
        model_name: "Whisper-CS v6 Large-v3 (pro)",
      });
    });
  });

  it("supports voiceprint quick enrollment, filtering, denoise toggle, and engine controls", async () => {
    const user = userEvent.setup();
    createHarness({
      engineRunning: false,
      healthOk: false,
      islandMode: "expanded",
    });
    render(<App />);

    await user.click(await screen.findByRole("button", { name: "快速录声纹" }));
    const nameInput = screen.getByLabelText("档案名称（如 owner）");
    await user.clear(nameInput);
    await user.type(nameInput, "alice");
    await user.click(screen.getByRole("button", { name: "录制 4 秒" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("enroll_speaker_profile", {
        name: "alice",
        duration_secs: 4,
      });
    });
    expect(await screen.findByRole("alert")).toHaveTextContent("声纹已录入并启用");

    await user.click(screen.getByRole("switch", { name: "频谱降噪" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ denoise: "none" }),
        }),
      );
    });

    await user.click(screen.getByRole("button", { name: "启动语音引擎" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("start_voice_engine");
    });
  });

  it("downloads an uninstalled flagship model with progress and cancel support", async () => {
    const user = userEvent.setup();
    const harness = createHarness({
      installed: false,
      modelPath: "",
      islandMode: "expanded",
    });
    render(<App />);

    await user.click(await screen.findByRole("button", { name: "下载 v6 Pro" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("download_hub_model", {
        model_id: "v6-large-v3-pro",
      });
    });
    act(() => {
      harness.listeners[EVENT_DOWNLOAD]?.({
        payload: {
          model_id: "v6-large-v3-pro",
          file_name: "model.bin",
          file_index: 1,
          file_count: 5,
          downloaded_bytes: 50,
          total_bytes: 100,
          percent: 55,
          mirror: "https://hf-mirror.com",
          stage: "downloading",
          message: null,
        },
      });
    });
    const cancelBtn = await screen.findByRole("button", { name: /55%/ });
    await user.click(cancelBtn);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_model_download");
    });
  });

  it("handles compact history preview, expand, copy, repaste, M4 feedback, and clear", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "expanded" });
    render(<App />);

    await user.click(await screen.findByRole("tab", { name: "历史" }));
    expect(await screen.findByText(/原始转写 Multi-UAV/)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "复制" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("copy_to_clipboard", {
        text: historyItem.text,
      });
    });

    await user.click(screen.getByRole("button", { name: "重贴" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("repaste_history_text", {
        text: historyItem.text,
      });
    });

    await user.click(screen.getByText(/原始转写 Multi-UAV/));
    await user.click(screen.getByRole("button", { name: "纠错" }));
    const editor = await screen.findByLabelText("纠错文本");
    await user.clear(editor);
    await user.type(editor, "Multi-UAV 协同 MAPPO");
    await user.click(screen.getByRole("button", { name: "纠错回流 M4" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("send_history_feedback", {
        id: "hist-1",
        corrected_text: "Multi-UAV 协同 MAPPO",
      });
    });

    await user.click(screen.getByRole("button", { name: "清空历史" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("clear_history");
    });
    expect(await screen.findByText("暂无听写记录")).toBeInTheDocument();
  });

  it("updates hotkey, dock position, and Kora sync from Settings tab", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "expanded" });
    render(<App />);

    await user.click(await screen.findByRole("tab", { name: "设置" }));
    await user.click(await screen.findByRole("button", { name: "Ctrl+Shift+Space" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ hotkey: "Ctrl+Shift+Space" }),
        }),
      );
    });

    await user.click(screen.getByRole("button", { name: "底部居中" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("snap_island_dock", {
        dock: "bottom",
      });
    });

    await user.click(screen.getByText("识别与热词增强"));
    await user.click(screen.getByRole("button", { name: "同步给 Kora 共享显存" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("sync_kora_asr_endpoint");
    });
    expect(await screen.findByRole("alert")).toHaveTextContent("已同步给 Kora");
  });

  it("protects shared Kora engine instances from being stopped and toggles EN/zh-CN", async () => {
    const user = userEvent.setup();
    createHarness({
      engineRunning: true,
      healthOk: true,
      shared: true,
      islandMode: "expanded",
    });
    render(<App />);

    expect(await screen.findAllByText("共享中")).not.toHaveLength(0);
    expect(screen.queryByRole("button", { name: "停止" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "EN" }));
    expect(await screen.findByRole("tab", { name: "Voice" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "History" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Settings" })).toBeInTheDocument();
  });

  it("cancels active recording and ticks elapsed time smoothly", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    createHarness({ initialState: "recording", engineRunning: true, healthOk: true });
    render(<App />);

    expect(await screen.findByText("00:04")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(1250);
    });
    expect(screen.getByText("00:05")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "取消" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_dictation");
    });
  });

  it("covers format helpers and bilingual i18n parity", () => {
    expect(padBars([0.5]).length).toBe(WAVEFORM_BAR_COUNT);
    expect(formatVram(2048)).toBe("2.0 GB");
    expect(formatSizeMb(781.1)).toBe("781 MB");
    expect(correctionDraft({ text: "raw", edited_text: "" }, undefined)).toBe("raw");
    expect(formatEngineError("ASR HTTP 429: busy", "en")).toBe("Voice engine busy (429)");
    expect(Object.keys(dictionaries["zh-CN"]).sort()).toEqual(
      Object.keys(dictionaries.en).sort(),
    );
  });

  it("updates health when engine event fires", async () => {
    const harness = createHarness({
      engineRunning: true,
      healthOk: false,
      islandMode: "expanded",
    });
    render(<App />);
    expect(await screen.findAllByText("唤醒中…")).not.toHaveLength(0);

    harness.setHealthOk(true);
    act(() => {
      harness.listeners[EVENT_ENGINE]?.({ payload: { running: true } });
    });
    expect(await screen.findAllByText("已就绪")).not.toHaveLength(0);
  });

  it("ignores Escape during active recording even before island-mode updates", async () => {
    const user = userEvent.setup();
    const harness = createHarness({
      engineRunning: true,
      healthOk: true,
      islandMode: "expanded",
    });
    render(<App />);

    await screen.findByTestId("island-expanded-drawer");
    act(() => {
      harness.listeners[EVENT_STATE]?.({
        payload: {
          state: "recording",
          text: "",
          error: null,
          elapsed_ms: 1000,
          pasted: false,
        },
      });
    });
    expect(screen.getByTestId("whisperflow-island")).toHaveAttribute("data-mode", "active");
    invokeMock.mockClear();

    await user.keyboard("{Escape}");
    expect(invokeMock).not.toHaveBeenCalledWith("set_island_mode", expect.anything());
  });

  it("merges latest backend settings before update_settings so Rust-side dock/speaker updates are never clobbered", async () => {
    const user = userEvent.setup();
    const harness = createHarness({
      engineRunning: true,
      healthOk: true,
      islandMode: "expanded",
      dock: "top",
    });
    render(<App />);
    await screen.findByTestId("island-expanded-drawer");

    // Simulate Rust-side snap_island_dock & speaker enrollment mutating persisted settings directly
    harness.settings.island_dock = "bottom";
    harness.settings.speaker_profile = "owner";

    await user.click(screen.getByRole("switch", { name: "频谱降噪" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            denoise: "none",
            island_dock: "bottom",
            speaker_profile: "owner",
          }),
        }),
      );
    });
  });

  it("initiates native drag beyond 6px on Idle capsule without expanding drawer", async () => {
    const dragSpy = vi
      .spyOn(tauriApi, "startIslandDragging")
      .mockResolvedValue(undefined);
    createHarness({ engineRunning: true, healthOk: true, islandMode: "idle" });
    render(<App />);

    const capsule = await screen.findByTestId("island-idle-capsule");
    fireEvent.pointerDown(capsule, { button: 0, clientX: 50, clientY: 18, pointerId: 1 });
    fireEvent.pointerMove(capsule, { clientX: 52, clientY: 19, pointerId: 1 });
    expect(dragSpy).not.toHaveBeenCalled();

    fireEvent.pointerMove(capsule, { clientX: 70, clientY: 45, pointerId: 1 });
    expect(dragSpy).toHaveBeenCalledTimes(1);
    fireEvent.pointerUp(capsule, { clientX: 70, clientY: 45, pointerId: 1 });
    fireEvent.click(capsule);

    expect(invokeMock).not.toHaveBeenCalledWith("set_island_mode", {
      mode: "expanded",
      immediate: true,
    });
    dragSpy.mockRestore();
  });

  it("selects and deletes speaker profiles and surfaces friendly errors", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "expanded" });
    const baseImpl = invokeMock.getMockImplementation();
    let failDelete = false;
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "delete_speaker_profile" && failDelete) {
        throw "删除说话人档案失败，请稍后重试";
      }
      return baseImpl?.(cmd, args as never);
    });
    render(<App />);

    await user.click(await screen.findByRole("button", { name: "owner" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ speaker_profile: "owner" }),
        }),
      );
    });

    failDelete = true;
    await user.click(screen.getByRole("button", { name: "删除 owner" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("删除说话人档案失败");

    failDelete = false;
    await user.click(screen.getByRole("button", { name: "删除 owner" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("delete_speaker_profile", { name: "owner" });
    });
  });

  it("filters and deletes single history items and shows repaste/M4 error banners", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "expanded" });
    const baseImpl = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "repaste_history_text") {
        throw "正在听写中，请先结束后再重新粘贴";
      }
      if (cmd === "send_history_feedback") {
        throw "纠错回流提交失败，请稍后重试";
      }
      return baseImpl?.(cmd, args as never);
    });
    render(<App />);

    await user.click(await screen.findByRole("tab", { name: "历史" }));
    const search = await screen.findByLabelText("搜索听写记录…");
    await user.type(search, "no-match-xyz");
    expect(await screen.findByText("暂无听写记录")).toBeInTheDocument();
    await user.clear(search);

    await user.click(screen.getByRole("button", { name: "重贴" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("正在听写中");

    await user.click(screen.getByText(/原始转写 Multi-UAV/));
    await user.click(screen.getByRole("button", { name: "纠错" }));
    await user.click(screen.getByRole("button", { name: "纠错回流 M4" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("纠错回流提交失败");

    await user.click(screen.getByRole("button", { name: "删除" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("delete_history_item", { id: "hist-1" });
    });
  });

  it("handles Kora empty/offline glossary and local model folder browse in Settings", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "expanded" });
    const baseImpl = invokeMock.getMockImplementation();
    let koraMode: "empty" | "offline" = "empty";
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "check_kora_glossary") {
        if (koraMode === "empty") return "";
        throw "无法连接 Kora，请确认知识库服务已启动";
      }
      return baseImpl?.(cmd, args as never);
    });
    render(<App />);

    await user.click(await screen.findByRole("tab", { name: "设置" }));
    await user.click(screen.getByText("识别与热词增强"));
    await user.click(screen.getByRole("button", { name: "测试拉取热词" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Kora 在线，但词表为空");

    koraMode = "offline";
    await user.click(screen.getByRole("button", { name: "测试拉取热词" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("无法连接 Kora");

    await user.click(screen.getByText("模型目录与高级配置"));
    await user.click(screen.getByRole("button", { name: "浏览模型目录" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("pick_folder");
      expect(invokeMock).toHaveBeenCalledWith("switch_voice_model", {
        model_path: V6_PATH,
        model_name: null,
      });
    });
  });

  it("ratchets zero unused i18n keys across active source files", () => {
    const rawSources = import.meta.glob("../**/*.{ts,tsx}", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const corpus = Object.entries(rawSources)
      .filter(([file]) => {
        const normalized = file.replace(/\\/g, "/");
        return (
          !normalized.includes("/__tests__/") &&
          !normalized.includes("/test/") &&
          !normalized.endsWith("/i18n.ts")
        );
      })
      .map(([, content]) => content)
      .join("\n");
    const unused = Object.keys(dictionaries["zh-CN"]).filter(
      (key) => !new RegExp(`(?:tx\\(|t\\([^,]+,\\s*)"${key}"`).test(corpus),
    );
    expect(unused).toEqual([]);
  });

  it("does not revert an expanded drawer back to idle when slow fetchModelHub resolves late", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "idle" });
    const baseImpl = invokeMock.getMockImplementation();
    let resolveHub!: (value: unknown) => void;
    const deferredHub = new Promise((resolve) => {
      resolveHub = resolve;
    });
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "fetch_model_hub") {
        return await deferredHub;
      }
      return baseImpl?.(cmd, args as never);
    });

    render(<App />);
    await user.click(await screen.findByTestId("island-idle-capsule"));
    expect(screen.getByTestId("whisperflow-island")).toHaveAttribute("data-mode", "expanded");

    await act(async () => {
      resolveHub({
        repo_id: DEFAULT_HUB_REPO_ID,
        updated_at: "2026-12-25",
        default_model: "v6-large-v3-pro",
        mirrors: ["https://huggingface.co", "https://hf-mirror.com"],
        models: [],
        gpu: {
          available: true,
          name: "NVIDIA Test GPU",
          vram_mb: 8188,
          recommended_model_id: "v6-large-v3-pro",
        },
        offline_fallback: false,
      });
      await Promise.resolve();
    });

    expect(screen.getByTestId("whisperflow-island")).toHaveAttribute("data-mode", "expanded");
    expect(screen.getByTestId("island-expanded-drawer")).toBeInTheDocument();
  });

  it("runs local diagnostics from folded Settings drawer, renders statuses, and copies sanitized report", async () => {
    const user = userEvent.setup();
    createHarness({ engineRunning: true, healthOk: true, islandMode: "expanded" });
    const baseImpl = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "run_doctor") {
        return {
          version: "0.2.0",
          locale: "zh-CN",
          generated_at: "2026-12-30T00:00:00Z",
          overall: "fail",
          pass_count: 4,
          warn_count: 1,
          fail_count: 1,
          checks: [
            {
              id: "microphone",
              status: "pass",
              title: "麦克风输入设备",
              summary: "已就绪：USB Mic（48000 Hz，1 声道）",
              hint: null,
            },
            {
              id: "proxy_port",
              status: "warn",
              title: "端口与代理隔离",
              summary: "目标地址 http://127.0.0.1:18000；检测到代理（HTTP_PROXY=http://***@127.0.0.1:7897）",
              hint: "建议配置 NO_PROXY=127.0.0.1,localhost",
            },
            {
              id: "model_integrity",
              status: "fail",
              title: "本地模型与校验",
              summary: "模型 v6-large-v3-pro SHA256 校验失败：model.bin",
              hint: "请在「模型与语音」重新下载该模型",
            },
          ],
        };
      }
      return baseImpl?.(cmd, args as never);
    });

    render(<App />);
    await user.click(await screen.findByRole("tab", { name: "设置" }));
    await user.click(screen.getByText("本地自检诊断"));
    await user.click(screen.getByRole("button", { name: "一键自检" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("run_doctor", {
        skip_sha256: false,
      });
    });

    const list = await screen.findByTestId("doctor-results-list");
    expect(within(list).getByText("正常")).toBeInTheDocument();
    expect(within(list).getByText("提醒")).toBeInTheDocument();
    expect(within(list).getByText("异常")).toBeInTheDocument();
    expect(within(list).getByText(/SHA256 校验失败/)).toBeInTheDocument();
    expect(within(list).getByText(/重新下载该模型/)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "复制诊断报告" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "copy_to_clipboard",
        expect.objectContaining({
          text: expect.stringContaining("http://***@127.0.0.1:7897"),
        }),
      );
    });
    expect(screen.getByRole("button", { name: "已复制报告 ✓" })).toBeInTheDocument();

    // Verify diagnostics failure shows localized fallback (never raw error) and clears stale results.
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "run_doctor") {
        throw new Error("raw internal panic stack trace");
      }
      return baseImpl?.(cmd, args as never);
    });
    await user.click(screen.getByRole("button", { name: "一键自检" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("本地自检执行失败");
    expect(screen.getByRole("alert")).not.toHaveTextContent("raw internal panic");
    expect(screen.queryByTestId("doctor-results-list")).not.toBeInTheDocument();
  });
});
