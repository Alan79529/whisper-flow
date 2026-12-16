import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import App from "../App";
import { EVENT_LEVEL, EVENT_STATE } from "../api/tauri";
import { DEFAULT_SETTINGS, type AppSettings, type HistoryItem } from "../types";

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

function createState() {
  const settings: AppSettings = { ...DEFAULT_SETTINGS };
  const history: HistoryItem[] = [{ ...historyItem }];
  let engineRunning = false;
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
        return {
          running: true,
          pid: 4242,
          model_path: settings.model_path,
          logs: ["whisper-cs-asr listening on 18000"],
          asr_mode: settings.asr_mode,
        };
      case "check_asr_health":
        return { ok: engineRunning, status: engineRunning ? 200 : 0, error: null };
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

  return { settings, history, listeners };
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
    expect(await screen.findByText("原始转写 Multi-UAV")).toBeInTheDocument();
    expect(screen.getByText(/410 ms/)).toBeInTheDocument();
    expect(screen.getByText("已粘贴")).toBeInTheDocument();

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
});
