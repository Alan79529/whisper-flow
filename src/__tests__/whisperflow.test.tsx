import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import App from "../App";
import { EVENT_DOWNLOAD, EVENT_ENGINE, EVENT_LEVEL, EVENT_STATE } from "../api/tauri";
import { dictionaries } from "../i18n";
import {
  correctionDraft,
  formatEngineError,
  formatSizeMb,
  formatVram,
  padBars,
} from "../lib/format";
import {
  APP_VERSION,
  DEFAULT_HUB_REPO_ID,
  DEFAULT_SETTINGS,
  WAVEFORM_BAR_COUNT,
  type AppSettings,
  type HistoryItem,
  type HubModelCard,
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
  text: "原始转写 Multi-UAV",
  edited_text: "",
  duration_ms: 4100,
  latency_ms: 410,
  model: "v6-large-v3-pro",
  pasted: true,
  feedback_sent: false,
  audio_file: "hist-1.wav",
};

function hubCard(partial: Partial<HubModelCard> & Pick<HubModelCard, "id" | "display_name">): HubModelCard {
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

function createState(options?: {
  engineRunning?: boolean;
  healthOk?: boolean;
  shared?: boolean;
  installed?: boolean;
  modelPath?: string;
}) {
  const settings: AppSettings = {
    ...DEFAULT_SETTINGS,
    model_path: options?.modelPath ?? (options?.installed === false ? "" : V6_PATH),
  };
  const history: HistoryItem[] = [{ ...historyItem }];
  let engineRunning = options?.engineRunning ?? false;
  let healthOk = options?.healthOk ?? false;
  const shared = options?.shared ?? false;
  const installed = options?.installed ?? true;
  const listeners: Record<string, EventHandler> = {};
  let downloadGate: { resolve: (value: string) => void; reject: (reason?: unknown) => void } | null =
    null;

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
  ];

  invokeMock.mockImplementation(async (cmd: string, args?: object) => {
    const payload = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "get_settings":
        return { ...settings };
      case "update_settings": {
        Object.assign(settings, payload.settings ?? {});
        return { ...settings };
      }
      case "get_history":
        return history.map((item) => ({ ...item }));
      case "clear_history":
        history.length = 0;
        return undefined;
      case "delete_history_item": {
        const index = history.findIndex((row) => row.id === payload.id);
        if (index >= 0) {
          history.splice(index, 1);
        }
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
      case "get_dictation_state":
        return {
          state: window.location.hash === "#pill" ? "recording" : "idle",
          text: "",
          error: null,
          elapsed_ms: window.location.hash === "#pill" ? 4000 : 0,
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
      case "discover_voice_engine":
        return {
          models: [
            {
              path: V6_PATH,
              name: "v6-large-v3-pro",
              tier: "pro",
              size_mb: 1484.2,
              recommended: true,
            },
            {
              path: V5_PATH,
              name: "v5-turbo-fast",
              tier: "fast",
              size_mb: 781.1,
              recommended: false,
            },
          ],
          repo_path: DEFAULT_SETTINGS.repo_path,
          recommended_model: V6_PATH,
        };
      case "get_gpu_info":
        return {
          available: true,
          name: "NVIDIA Test GPU",
          vram_mb: 8188,
          recommended_model_id: "v6-large-v3-pro",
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
          model: healthOk ? (settings.model_path.includes("v5") ? "v5-turbo-fast" : "v6-large-v3-pro") : null,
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

describe("WhisperFlow Slice B", () => {
  beforeEach(() => {
    window.location.hash = "";
    document.documentElement.className = "";
    document.body.className = "";
    createState();
  });

  afterEach(() => {
    cleanup();
    window.location.hash = "";
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it("renders the Dynamic-Island capsule across recording, transcribing, done, and error", async () => {
    window.location.hash = "#pill";
    render(<App />);

    const pill = await screen.findByTestId("whisperflow-pill");
    expect(pill).toBeInTheDocument();
    expect(pill.className).toContain("w-[280px]");
    expect(pill.className).toContain("h-[64px]");
    expect(document.documentElement).toHaveClass("pill-mode");
    expect(await screen.findByText("00:04")).toBeInTheDocument();

    await waitFor(() => {
      expect(listenMock).toHaveBeenCalled();
    });
    const levelHandler = listenMock.mock.calls.find((call) => call[0] === EVENT_LEVEL)?.[1] as
      | EventHandler
      | undefined;
    const stateHandler = listenMock.mock.calls.find((call) => call[0] === EVENT_STATE)?.[1] as
      | EventHandler
      | undefined;
    expect(levelHandler).toBeTypeOf("function");
    expect(stateHandler).toBeTypeOf("function");

    levelHandler?.({
      payload: {
        level: 0.72,
        bars: Array.from({ length: 14 }, () => 0.85),
      },
    });
    expect(screen.getAllByTestId("waveform-bar")).toHaveLength(14);

    act(() => {
      levelHandler?.({
        payload: {
          level: 0.9,
          bars: [
            ...Array.from({ length: 10 }, () => 0.2),
            ...Array.from({ length: 14 }, () => 1),
          ],
        },
      });
    });
    const heights = screen.getAllByTestId("waveform-bar").map((bar) => bar.getAttribute("style"));
    expect(heights.every((style) => style?.includes("100%"))).toBe(true);

    stateHandler?.({
      payload: {
        state: "transcribing",
        text: "",
        error: null,
        elapsed_ms: 4100,
        pasted: false,
      },
    });
    expect(await screen.findByText("转写中…")).toBeInTheDocument();

    stateHandler?.({
      payload: {
        state: "done",
        text: "已粘贴到光标处",
        error: null,
        elapsed_ms: 4100,
        pasted: true,
      },
    });
    expect(await screen.findByText("已粘贴")).toBeInTheDocument();

    stateHandler?.({
      payload: {
        state: "error",
        text: "",
        error: "mic denied",
        elapsed_ms: 0,
        pasted: false,
      },
    });
    expect(await screen.findByText("mic denied")).toBeInTheDocument();
  });

  it("cancels recording from the floating pill", async () => {
    const user = userEvent.setup();
    window.location.hash = "#pill";
    render(<App />);
    await screen.findByTestId("whisperflow-pill");
    await user.click(screen.getByRole("button", { name: "取消" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_dictation");
    });
  });

  it("renders History, edits an item, and submits M4 feedback", async () => {
    const user = userEvent.setup();
    render(<App />);

    const dashboard = await screen.findByTestId("whisperflow-dashboard");
    expect(within(dashboard).getByRole("tab", { name: "听写历史" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(await screen.findByText("原始转写 Multi-UAV", { selector: "p" })).toBeInTheDocument();
    expect(screen.getByText(/410 ms/)).toBeInTheDocument();
    expect(screen.getByText("已粘贴")).toBeInTheDocument();
    expect(screen.getByText("已缓存音频")).toBeInTheDocument();
    expect(screen.getByText("v6-large-v3-pro")).toBeInTheDocument();

    const editor = await screen.findByLabelText("纠错文本");
    expect(editor).toHaveValue("原始转写 Multi-UAV");
    await user.clear(editor);
    await user.type(editor, "Multi-UAV 协同 MAPPO");
    await user.click(screen.getByRole("button", { name: "纠错回流 M4" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("send_history_feedback", {
        id: "hist-1",
        corrected_text: "Multi-UAV 协同 MAPPO",
      });
    });
    expect(await screen.findByText("已回流 M4 ✓")).toBeInTheDocument();
  });

  it("searches, copies, deletes, and clears history", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByText("原始转写 Multi-UAV", { selector: "p" });

    await user.type(screen.getByLabelText("搜索听写记录…"), "no-such-clip");
    expect(await screen.findByText("暂无听写记录")).toBeInTheDocument();
    await user.clear(screen.getByLabelText("搜索听写记录…"));
    expect(await screen.findByText("原始转写 Multi-UAV", { selector: "p" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "复制" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("copy_to_clipboard", {
        text: "原始转写 Multi-UAV",
      });
    });

    await user.click(screen.getByRole("button", { name: "删除" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("delete_history_item", { id: "hist-1" });
    });
    expect(await screen.findByText("暂无听写记录")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "清空历史" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("clear_history");
    });
  });

  it("updates hotkey and trigger mode, then previews the Kora glossary", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByTestId("whisperflow-dashboard");

    await user.click(screen.getByRole("tab", { name: "快捷键与精度" }));
    await user.click(screen.getByRole("button", { name: "Ctrl+Shift+Space" }));
    await user.click(screen.getByRole("button", { name: "保存快捷键" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ hotkey: "Ctrl+Shift+Space" }),
        }),
      );
    });

    await user.click(screen.getByRole("button", { name: /按住说话 \/ 松手粘贴/ }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ trigger_mode: "push_to_talk" }),
        }),
      );
    });

    await user.click(screen.getByRole("button", { name: "测试拉取热词" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({
            kora_server_url: DEFAULT_SETTINGS.kora_server_url,
          }),
        }),
      );
      expect(invokeMock).toHaveBeenCalledWith("check_kora_glossary");
    });
    expect(await screen.findByText(/Multi-UAV, MEC, MAPPO/)).toBeInTheDocument();
  });

  it("toggles dictation capability boosters", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("tab", { name: "快捷键与精度" }));

    await user.selectOptions(screen.getByLabelText("识别语言"), "en");
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ language: "en" }),
        }),
      );
    });

    await user.click(screen.getByRole("switch", { name: "词表规范拼写纠偏" }));
    await user.click(screen.getByRole("switch", { name: "按应用场景自动注词" }));
    await user.click(screen.getByRole("switch", { name: "M4 个人纠错热词" }));
    await user.click(screen.getByRole("switch", { name: "保留本地音频供 M4 LoRA" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ glossary_postprocess: false }),
        }),
      );
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ app_aware_context: false }),
        }),
      );
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ feedback_hotwords_enabled: false }),
        }),
      );
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ retain_feedback_audio: false }),
        }),
      );
    });
  });

  it("shows discovered models and starts/stops the local voice engine", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByTestId("whisperflow-dashboard");

    await user.click(screen.getByRole("tab", { name: "语音引擎" }));
    expect(await screen.findByText("Whisper-CS v6 Large-v3 (pro)")).toBeInTheDocument();
    expect(screen.getByText("推荐")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "本地 CT2 目录" }));
    expect(await screen.findByText("v6-large-v3-pro")).toBeInTheDocument();
    expect(screen.getByText("v5-turbo-fast")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "启动语音引擎" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("start_voice_engine");
    });

    await user.click(screen.getByRole("button", { name: "停止" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("stop_voice_engine");
    });
  });

  it("renders official hub cards, downloads with progress, and cancels", async () => {
    const user = userEvent.setup();
    const harness = createState({ installed: false, modelPath: "" });
    render(<App />);
    await user.click(await screen.findByRole("tab", { name: "语音引擎" }));
    expect(await screen.findByText("还没有可用的语音模型")).toBeInTheDocument();
    expect(screen.getByLabelText("下载镜像")).toBeInTheDocument();
    expect(screen.getByText("Whisper-CS v6 Large-v3 (pro)")).toBeInTheDocument();
    expect(screen.getByText("Pro 32D", { exact: false })).toBeInTheDocument();

    await user.click(screen.getAllByRole("button", { name: /^下载/ })[0]!);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("download_hub_model", {
        model_id: "v6-large-v3-pro",
      });
    });
    await waitFor(() => {
      expect(harness.listeners[EVENT_DOWNLOAD]).toBeTypeOf("function");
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
          percent: 50,
          mirror: "https://hf-mirror.com",
          stage: "downloading",
          message: null,
        },
      });
    });
    expect(await screen.findByText(/model.bin · 50%/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "取消下载" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_model_download");
    });
  });

  it("hot-switches an installed hub model and refreshes telemetry", async () => {
    const user = userEvent.setup();
    createState({ engineRunning: true, healthOk: true, modelPath: V5_PATH });
    render(<App />);
    expect(await screen.findByText(/v5-turbo-fast · CUDA · 2.0 GB/)).toBeInTheDocument();

    await user.click(screen.getByRole("tab", { name: "语音引擎" }));
    await user.click(await screen.findByRole("button", { name: "切换模型" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("switch_voice_model", {
        model_path: V6_PATH,
        model_name: "Whisper-CS v6 Large-v3 (pro)",
      });
    });
    expect(await screen.findByText(/v6-large-v3-pro · CUDA · 2.0 GB/)).toBeInTheDocument();
  });

  it("syncs the ASR endpoint to Kora for shared VRAM", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("tab", { name: "语音引擎" }));
    await user.click(await screen.findByRole("button", { name: "同步给 Kora 共享显存" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("sync_kora_asr_endpoint");
    });
    expect(await screen.findByRole("alert")).toHaveTextContent("已同步给 Kora");
  });

  it("toggles zh-CN and English copy from the language switcher", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("tab", { name: "听写历史" });

    await user.click(screen.getByRole("button", { name: "EN" }));
    expect(await screen.findByRole("tab", { name: "History" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Hotkeys & Accuracy" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Dictation" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "中" }));
    expect(await screen.findByRole("tab", { name: "听写历史" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "快捷键与精度" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "开始/停止听写" })).toBeInTheDocument();
  });

  it("shows a one-click engine start control and auto-start toggle", async () => {
    const user = userEvent.setup();
    render(<App />);
    const dashboard = await screen.findByTestId("whisperflow-dashboard");
    expect(within(dashboard).getByText(`v${APP_VERSION}`)).toBeInTheDocument();
    expect(within(dashboard).getByText("语音引擎未就绪")).toBeInTheDocument();
    expect(
      within(dashboard).getByRole("button", { name: "⚡ 一键启动引擎" }),
    ).toBeInTheDocument();

    await user.click(within(dashboard).getByRole("button", { name: "⚡ 一键启动引擎" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("start_voice_engine");
    });
    expect(await screen.findByText("语音引擎已就绪")).toBeInTheDocument();
    expect(await screen.findByText(/v6-large-v3-pro · CUDA · 2.0 GB/)).toBeInTheDocument();

    await user.click(screen.getByRole("tab", { name: "语音引擎" }));
    const autoStart = screen.getByRole("switch", {
      name: "启动软件时自动唤醒本机语音引擎",
    });
    expect(autoStart).toHaveAttribute("aria-checked", "true");
    await user.click(autoStart);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "update_settings",
        expect.objectContaining({
          settings: expect.objectContaining({ auto_start_engine: false }),
        }),
      );
    });
  });

  it("shows a pulsing starting badge while the managed engine warms up", async () => {
    const harness = createState({ engineRunning: true, healthOk: false });
    render(<App />);
    expect(await screen.findByText("正在唤醒语音引擎…")).toBeInTheDocument();
    await waitFor(() => {
      expect(listenMock).toHaveBeenCalledWith(EVENT_ENGINE, expect.any(Function));
    });

    harness.setHealthOk(true);
    harness.listeners[EVENT_ENGINE]?.({ payload: { running: true } });
    expect(await screen.findByText("语音引擎已就绪")).toBeInTheDocument();
  });

  it("shows GPU telemetry and the shared-instance badge", async () => {
    createState({ engineRunning: true, healthOk: true, shared: true });
    render(<App />);
    expect(await screen.findByText(/v6-large-v3-pro · CUDA · 2.0 GB/)).toBeInTheDocument();
    expect(screen.getByText("复用本机已有实例")).toBeInTheDocument();
  });

  it("formats raw transcribe connection errors for the user", async () => {
    const raw =
      "transcribe: error sending request for url (http://127.0.0.1:18000/v1/audio/transcriptions)";
    expect(formatEngineError(raw, "zh-CN")).toContain("无法连接本地语音引擎");
    expect(formatEngineError(raw, "en")).toBe("Local voice engine unreachable");
    expect(formatEngineError("operation timed out", "en")).toBe("Transcription timed out");
    expect(formatEngineError("ASR HTTP 429: busy", "en")).toBe("Voice engine busy (429)");
    expect(formatEngineError(raw, "zh-CN")).not.toContain("127.0.0.1:18000");
    expect(formatEngineError("ASR HTTP 503: loading", "en")).toBe(
      "Voice engine is still loading, please retry",
    );
    expect(formatEngineError("ASR HTTP 500: boom", "zh-CN")).toContain("内部错误");

    const { listeners } = createState();
    render(<App />);
    await screen.findByText("原始转写 Multi-UAV", { selector: "p" });
    await waitFor(() => {
      expect(listeners[EVENT_STATE]).toBeTypeOf("function");
    });
    listeners[EVENT_STATE]?.({
      payload: {
        state: "error",
        text: "",
        error: raw,
        elapsed_ms: 0,
        pasted: false,
      },
    });
    expect(screen.queryByText(/error sending request for url/)).not.toBeInTheDocument();
    expect(await screen.findByText(/无法连接本地语音引擎/)).toBeInTheDocument();
  });

  it("ticks the floating pill timer while recording", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    window.location.hash = "#pill";
    render(<App />);
    expect(await screen.findByText("00:04")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(screen.getByText("00:05")).toBeInTheDocument();
  });

  it("shows M4 action errors on the history tab", async () => {
    const user = userEvent.setup();
    const previous = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "send_history_feedback") {
        throw "voice engine offline";
      }
      return previous?.(cmd, args as never);
    });
    render(<App />);
    const editor = await screen.findByLabelText("纠错文本");
    await user.clear(editor);
    await user.type(editor, "Multi-UAV");
    await user.click(screen.getByRole("button", { name: "纠错回流 M4" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("voice engine offline");
    expect(screen.getByRole("tab", { name: "听写历史" })).toHaveAttribute("aria-selected", "true");
  });

  it("shows bilingual feedback when the Kora glossary is empty or offline", async () => {
    const user = userEvent.setup();
    const previous = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "check_kora_glossary") {
        return "";
      }
      return previous?.(cmd, args as never);
    });
    render(<App />);
    await user.click(await screen.findByRole("tab", { name: "快捷键与精度" }));
    await user.click(screen.getByRole("button", { name: "测试拉取热词" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Kora 在线，但词表为空");

    invokeMock.mockImplementation(async (cmd: string, args?: object) => {
      if (cmd === "check_kora_glossary") {
        throw "kora unreachable";
      }
      return previous?.(cmd, args as never);
    });
    await user.click(screen.getByRole("button", { name: "测试拉取热词" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("kora unreachable");
  });
});

describe("format helpers", () => {
  it("takes the newest waveform bars", () => {
    const bars = Array.from({ length: 24 }, (_, index) => index + 1);
    const newest = padBars(bars);
    expect(newest).toHaveLength(WAVEFORM_BAR_COUNT);
    expect(newest[0]).toBe(11);
    expect(newest[13]).toBe(24);
  });

  it("falls back to original text when edited_text is empty", () => {
    expect(
      correctionDraft({ text: "原始转写 Multi-UAV", edited_text: "" }, undefined),
    ).toBe("原始转写 Multi-UAV");
    expect(
      correctionDraft({ text: "原始转写", edited_text: "已纠正" }, undefined),
    ).toBe("已纠正");
    expect(
      correctionDraft({ text: "原始转写", edited_text: "" }, "草稿"),
    ).toBe("草稿");
  });

  it("formats VRAM and model sizes", () => {
    expect(formatVram(2048)).toBe("2.0 GB");
    expect(formatVram(781)).toBe("781 MB");
    expect(formatSizeMb(1484.2)).toBe("1.4 GB");
    expect(formatSizeMb(781.1)).toBe("781 MB");
  });
});

describe("i18n hygiene", () => {
  it("keeps zh-CN and en keys in parity", () => {
    expect(Object.keys(dictionaries.en).sort()).toEqual(Object.keys(dictionaries["zh-CN"]).sort());
  });
});
