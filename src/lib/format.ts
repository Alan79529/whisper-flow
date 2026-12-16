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
  const next = bars.slice(0, WAVEFORM_BAR_COUNT);
  while (next.length < WAVEFORM_BAR_COUNT) {
    next.push(0.18);
  }
  return next;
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
      : "无法连接本地语音引擎 (127.0.0.1:18000)，请点击「启动引擎」或在语音引擎页检查模型路径";
  }
  if (lower.includes("timed out") || /\btimeout\b/.test(lower)) {
    return english ? "Transcription timed out" : "语音转写超时，请稍后重试";
  }
  if (lower.includes("429") || lower.includes("too many requests")) {
    return english ? "Voice engine busy (429)" : "语音引擎繁忙，请稍候再试";
  }
  return message;
}
