import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import App from "../App";
import { EVENT_ENGINE, EVENT_LEVEL, EVENT_STATE } from "../api/tauri";
import { correctionDraft, formatEngineError, padBars } from "../lib/format";
import { APP_VERSION, DEFAULT_SETTINGS, WAVEFORM_BAR_COUNT, type AppSettings, type HistoryItem } from "../types";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

type EventHandler = (event: { payload: unknown }) => void;

const invokeMock = vi.mocked(invoke);
const listenMock = vi.mocked(listen);

const historyItem: HistoryItem = {
  id: "hist-1",
  created_at: "2026-12-16T01:00:00.000Z",
  text: "原始转写 Multi-UAV",
  edited_text: "",
  duration_ms: 4100,
  latency_ms: 410,
  model: "exp07_dpo_grpo",
  pasted: true,
  feedback_sent: false,
};

function createState(options?: { engineRunning?: boolean; healthOk?: boolean }) {
  const settings: AppSettings = { ...DEFAULT_SETTINGS };
  const history: HistoryItem[] = [{ ...historyItem }];
  let engineRunning = options?.engineRunning ?? false;
  let healthOk = options?.healthOk ?? false;
  const listeners: Record<string, EventHandler> = {};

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
      case "delete_history_item":
        return undefined;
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
              path: "D:\\hf_cache\\exported\\v2_4way\\exp07_dpo_grpo",
              name: "exp07_dpo_grpo",
              recommended: true,
            },
            {
              path: "D:\\hf_cache\\exported\\v2_4way\\soup_dpo50_grpo50",
              name: "soup_dpo50_grpo50",
              recommended: false,
            },
          ],
          repo_path: "D:\\VscodeProject\\Python\\Project\\whisper-cs-asr",
          recommended_model: "D:\\hf_cache\\exported\\v2_4way\\exp07_dpo_grpo",
        };
      case "get_voice_engine_status":
      case "stop_voice_engine":
        engineRunning = cmd === "get_voice_engine_status" ? engineRunning : false;
        return {
          running: engineRunning,
          pid: engineRunning ? 4242 : null,
          model_path: settings.model_path || null,
          logs: engineRunning ? ["whisper-cs-asr listening on 18000"] : [],
          asr_mode: settings.asr_mode,
        };
      case "start_voice_engine":
        engineRunning = true;
        healthOk = true;
        return {
          running: true,
          pid: 4242,
          model_path: settings.model_path,
          logs: ["whisper-cs-asr listening on 18000"],
          asr_mode: settings.asr_mode,
        };
      case "check_asr_health":
        return { ok: healthOk, status: healthOk ? 200 : 0, error: null };
      case "check_kora_glossary":
        return "Multi-UAV, MEC, MAPPO";
      case "pick_folder":
        return "D:\\hf_cache\\exported\\v2_4way\\exp07_dpo_grpo";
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

  it("updates hotkey and trigger mode, then previews the Kora glossary", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByTestId("whisperflow-dashboard");

    await user.click(screen.getByRole("tab", { name: "快捷键与注入" }));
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

  it("shows discovered models and starts/stops the local voice engine", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByTestId("whisperflow-dashboard");

    await user.click(screen.getByRole("tab", { name: "语音引擎" }));
    expect(await screen.findByText("exp07_dpo_grpo")).toBeInTheDocument();
    expect(screen.getByText("推荐")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "启动语音引擎" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("start_voice_engine");
    });

    await user.click(screen.getByRole("button", { name: "停止" }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("stop_voice_engine");
    });
  });

  it("toggles zh-CN and English copy from the language switcher", async () => {
    const user = userEvent.setup();
    render(<App />);
    await screen.findByRole("tab", { name: "听写历史" });

    await user.click(screen.getByRole("button", { name: "EN" }));
    expect(await screen.findByRole("tab", { name: "History" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Hotkeys & Paste" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start Dictation" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "中" }));
    expect(await screen.findByRole("tab", { name: "听写历史" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "快捷键与注入" })).toBeInTheDocument();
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
    await user.click(await screen.findByRole("tab", { name: "快捷键与注入" }));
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
});
