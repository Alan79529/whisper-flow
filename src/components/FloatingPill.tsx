import { AlertCircle, Check, AudioLines } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  cancelDictation,
  getDictationState,
  getSettings,
  onLevel,
  onLocale,
  onState,
} from "../api/tauri";
import { normalizeLocale, t, type Locale } from "../i18n";
import { formatElapsed, formatEngineError, padBars, truncate } from "../lib/format";
import { IDLE_SNAPSHOT, WAVEFORM_BAR_COUNT, type StateSnapshot } from "../types";

export function FloatingPill() {
  const [locale, setLocale] = useState<Locale>("zh-CN");
  const [snap, setSnap] = useState<StateSnapshot>(IDLE_SNAPSHOT);
  const [bars, setBars] = useState<number[]>(() => padBars([]));
  const [tick, setTick] = useState(0);
  const originRef = useRef<number | null>(null);

  useEffect(() => {
    const pending: Array<Promise<() => void>> = [];
    void getSettings().then((settings) => setLocale(normalizeLocale(settings.locale)));
    void getDictationState().then(setSnap);
    pending.push(onState(setSnap));
    pending.push(onLocale((value) => setLocale(normalizeLocale(value))));
    pending.push(
      onLevel((payload) => {
        setBars(padBars(payload.bars));
      }),
    );
    return () => {
      pending.forEach((promise) => {
        void promise.then((unlisten) => unlisten());
      });
    };
  }, []);

  useEffect(() => {
    if (snap.state !== "recording") {
      originRef.current = null;
      return undefined;
    }
    if (originRef.current === null) {
      originRef.current = Date.now() - snap.elapsed_ms;
    }
    const id = window.setInterval(() => setTick((value) => value + 1), 250);
    return () => window.clearInterval(id);
  }, [snap.state, snap.elapsed_ms]);

  const elapsedMs =
    snap.state === "recording" && originRef.current !== null
      ? Math.max(snap.elapsed_ms, Date.now() - originRef.current)
      : snap.elapsed_ms;
  void tick;

  const label = useMemo(() => {
    if (snap.state === "transcribing") {
      const waking = snap.text.trim();
      return waking ? truncate(waking, 28) : t(locale, "transcribing");
    }
    if (snap.state === "done") {
      if (snap.pasted) {
        return t(locale, "pasted");
      }
      if (snap.error) {
        return truncate(snap.error, 28);
      }
      return truncate(snap.text || t(locale, "done"), 28);
    }
    if (snap.state === "error") {
      return truncate(formatEngineError(snap.error || t(locale, "error"), locale), 28);
    }
    return null;
  }, [locale, snap]);

  return (
    <div
      data-testid="whisperflow-pill"
      className="flex h-[64px] w-[280px] items-center overflow-hidden rounded-full border border-white/15 bg-slate-950/92 px-4 py-2 text-white shadow-[0_12px_40px_rgba(0,0,0,0.45)] backdrop-blur-xl"
    >
      {snap.state === "recording" ? (
        <>
          <span className="wf-pulse mr-2 size-2.5 shrink-0 rounded-full bg-rose-500" />
          <div className="flex h-7 flex-1 items-end gap-px pr-2">
            {bars.slice(0, WAVEFORM_BAR_COUNT).map((value, index) => (
              <span
                key={index}
                data-testid="waveform-bar"
                className="wf-bar w-[5px] rounded-full bg-white/90"
                style={{ height: `${Math.max(18, Math.min(100, value * 100))}%` }}
              />
            ))}
          </div>
          <span className="mr-1 font-mono text-[11px] tabular-nums text-white/80">
            {formatElapsed(elapsedMs)}
          </span>
          <button
            type="button"
            aria-label={t(locale, "cancel")}
            className="flex size-6 shrink-0 items-center justify-center rounded-full text-sm text-white/70 hover:bg-white/10 hover:text-white"
            onClick={() => {
              void cancelDictation().then(setSnap);
            }}
          >
            ×
          </button>
        </>
      ) : (
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {snap.state === "transcribing" ? (
            <AudioLines className="wf-spin size-4 shrink-0 text-indigo-400" />
          ) : null}
          {snap.state === "done" ? (
            <Check className="size-4 shrink-0 text-emerald-400" />
          ) : null}
          {snap.state === "error" ? (
            <AlertCircle className="size-4 shrink-0 text-rose-400" />
          ) : null}
          <span className="truncate text-[13px] font-medium tracking-tight">
            {label ?? t(locale, "appName")}
          </span>
        </div>
      )}
    </div>
  );
}
