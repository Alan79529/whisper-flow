import { WAVEFORM_BAR_COUNT } from "../types";

export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
}

export function formatDuration(ms: number): string {
  if (ms < 1000) {
    return `${ms} ms`;
  }
  return `${(ms / 1000).toFixed(1)} s`;
}

export function formatLatency(ms: number): string {
  return `${ms} ms`;
}

export function formatVram(vramMb: number | null | undefined): string {
  if (vramMb == null || Number.isNaN(vramMb) || vramMb <= 0) {
    return "—";
  }
  if (vramMb >= 1024) {
    return `${(vramMb / 1024).toFixed(1)} GB`;
  }
  return `${Math.round(vramMb)} MB`;
}

export function formatSizeMb(sizeMb: number | null | undefined): string {
  if (sizeMb == null || Number.isNaN(sizeMb) || sizeMb <= 0) {
    return "—";
  }
  if (sizeMb >= 1024) {
    return `${(sizeMb / 1024).toFixed(1)} GB`;
  }
  if (sizeMb >= 10) {
    return `${Math.round(sizeMb)} MB`;
  }
  return `${sizeMb.toFixed(1)} MB`;
}

export function pathsMatch(left: string, right: string): boolean {
  const normalize = (value: string) =>
    value
      .trim()
      .replace(/^\\\\\?\\/, "")
      .replace(/\//g, "\\")
      .replace(/\\+$/, "")
      .toLowerCase();
  const a = normalize(left);
  return a.length > 0 && a === normalize(right);
}

export function truncate(text: string, max = 42): string {
  const trimmed = text.trim();
  if (trimmed.length <= max) {
    return trimmed;
  }
  return `${trimmed.slice(0, max - 1)}…`;
}

export function formatTimestamp(iso: string, locale: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  return date.toLocaleString(locale === "en" ? "en-US" : "zh-CN", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function padBars(bars: number[]): number[] {
  const next = bars.slice(-WAVEFORM_BAR_COUNT);
  while (next.length < WAVEFORM_BAR_COUNT) {
    next.unshift(0.18);
  }
  return next;
}

export function correctionDraft(
  item: { text: string; edited_text: string },
  draft: string | undefined,
): string {
  if (draft !== undefined) {
    return draft;
  }
  return item.edited_text.trim().length > 0 ? item.edited_text : item.text;
}

export function invokeErrorMessage(error: unknown, fallback: string): string {
  if (typeof error === "string" && error.trim()) {
    return error;
  }
  if (error instanceof Error && error.message.trim()) {
    return error.message;
  }
  return fallback;
}

export function formatEngineError(message: string, locale: string): string {
  const lower = message.toLowerCase();
  const english = locale.toLowerCase().startsWith("en");
  if (
    lower.includes("error sending request") ||
    lower.includes("connection refused") ||
    lower.includes("error trying to connect") ||
    lower.includes("tcp connect")
  ) {
    return english
      ? "Local voice engine unreachable"
      : "无法连接本地语音引擎，请点击「启动引擎」或在语音引擎页检查模型路径";
  }
  if (lower.includes("timed out") || /\btimeout\b/.test(lower)) {
    return english ? "Transcription timed out" : "语音转写超时，请稍后重试";
  }
  if (lower.includes("429") || lower.includes("too many requests")) {
    return english ? "Voice engine busy (429)" : "语音引擎繁忙，请稍候再试";
  }
  if (lower.includes("503") || lower.includes("still loading")) {
    return english
      ? "Voice engine is still loading, please retry"
      : "语音引擎正在加载模型，请稍候再试";
  }
  if (lower.includes("asr http 500") || /http 500\b/.test(lower) || lower.includes("internal error")) {
    return english
      ? "Voice engine error, check logs"
      : "语音引擎内部错误，请查看引擎日志";
  }
  if (lower.includes("no default input") || lower.includes("no microphone")) {
    return english ? "No microphone found" : "未检测到麦克风，请检查输入设备";
  }
  if (
    lower.includes("microphone disconnected") ||
    lower.includes("device is no longer available")
  ) {
    return english ? "Microphone disconnected" : "麦克风已断开，请重新连接后重试";
  }
  if (lower.includes("no speech") || (lower.includes("empty") && lower.includes("transcript"))) {
    return english ? "No speech detected" : "未识别到有效语音，请靠近麦克风后重试";
  }
  return message;
}
