import { AudioLines } from "lucide-react";
import { checkAsrHealth, startVoiceEngine, toggleDictation } from "../api/tauri";
import { t, type Locale, type MessageKey } from "../i18n";
import { formatEngineError, formatVram, invokeErrorMessage } from "../lib/format";
import type {
  AppSettings,
  Banner,
  EngineStatus,
  HealthStatus,
  StateSnapshot,
} from "../types";

export function StatusHeader({
  settings,
  health,
  engine,
  snap,
  locale,
  switching,
  onEngine,
  onHealth,
  onSnap,
  onBanner,
}: {
  settings: AppSettings;
  health: HealthStatus;
  engine: EngineStatus;
  snap: StateSnapshot;
  locale: Locale;
  switching: boolean;
  onEngine: (status: EngineStatus) => void;
  onHealth: (health: HealthStatus) => void;
  onSnap: (snap: StateSnapshot) => void;
  onBanner: (banner: Banner | null) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const statusLabel =
    snap.state === "recording"
      ? tx("recording")
      : snap.state === "transcribing"
        ? tx("transcribing")
        : snap.state === "done"
          ? snap.pasted
            ? tx("pasted")
            : tx("done")
          : snap.state === "error"
            ? formatEngineError(snap.error || tx("error"), locale)
            : tx("idle");
  const readyLabel = switching
    ? tx("engineSwitching")
    : health.ok
      ? tx("engineHealthy")
      : engine.running
        ? tx("engineStarting")
        : tx("engineWarm");
  const device = (health.device || "").toUpperCase();
  const telemetry = [health.model, device, formatVram(health.vram_mb)]
    .filter((part) => part && part !== "—")
    .join(" · ");

  return (
    <section className="rounded-[28px] border border-white/70 bg-white/80 p-5 shadow-[0_20px_50px_rgba(28,25,23,0.06)] backdrop-blur dark:border-white/10 dark:bg-white/5">
      <div className="flex flex-wrap items-center gap-2">
        <span className="rounded-full bg-stone-900 px-3 py-1 text-xs font-semibold text-white dark:bg-white dark:text-stone-900">
          {settings.hotkey}
        </span>
        <span className="rounded-full bg-indigo-50 px-3 py-1 text-xs font-semibold text-indigo-700 dark:bg-indigo-400/15 dark:text-indigo-200">
          {settings.trigger_mode === "push_to_talk" ? tx("pttBadge") : tx("toggleBadge")}
        </span>
        <span
          className={`rounded-full px-3 py-1 text-xs font-semibold ${
            switching || (engine.running && !health.ok)
              ? "animate-pulse bg-indigo-50 text-indigo-700 dark:bg-indigo-400/15 dark:text-indigo-200"
              : health.ok
                ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-200"
                : "bg-amber-50 text-amber-800 dark:bg-amber-400/15 dark:text-amber-200"
          }`}
        >
          {readyLabel}
        </span>
        {!health.ok && !engine.running && !switching && settings.asr_mode === "managed" ? (
          <button
            type="button"
            className="rounded-full bg-indigo-600 px-3 py-1 text-xs font-semibold text-white shadow-sm hover:bg-indigo-500"
            onClick={() => {
              void (async () => {
                try {
                  const status = await startVoiceEngine();
                  onEngine(status);
                  onHealth(await checkAsrHealth());
                  onBanner(null);
                } catch (error) {
                  onBanner({
                    kind: "error",
                    text: invokeErrorMessage(error, tx("engineStartFailed")),
                  });
                }
              })();
            }}
          >
            {tx("startEngineNow")}
          </button>
        ) : null}
        {health.ok && telemetry ? (
          <span className="rounded-full bg-stone-100 px-3 py-1 text-xs font-semibold text-stone-700 dark:bg-white/10 dark:text-stone-200">
            {telemetry}
          </span>
        ) : null}
        {engine.shared_instance ? (
          <span className="rounded-full bg-violet-50 px-3 py-1 text-xs font-semibold text-violet-700 dark:bg-violet-400/15 dark:text-violet-200">
            {tx("sharedInstance")}
          </span>
        ) : engine.managed_by_self ? (
          <span className="rounded-full bg-stone-100 px-3 py-1 text-xs font-semibold text-stone-600 dark:bg-white/10 dark:text-stone-300">
            {tx("managedLocalBadge")}
          </span>
        ) : null}
        <span className="rounded-full bg-sky-50 px-3 py-1 text-xs font-semibold text-sky-800 dark:bg-sky-400/15 dark:text-sky-200">
          {settings.kora_glossary_enabled ? tx("koraOn") : tx("koraOff")} · {settings.kora_server_url}
        </span>
        <button
          type="button"
          className="ml-auto rounded-full bg-indigo-600 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-indigo-500"
          onClick={() => {
            void toggleDictation().then(onSnap);
          }}
        >
          {tx("startStopDictation")}
        </button>
      </div>
      <div className="mt-4 flex items-center gap-2 rounded-2xl bg-stone-50 px-4 py-3 text-sm dark:bg-black/30">
        <AudioLines className="size-4 text-indigo-500" />
        <span className="font-medium">{tx("liveTranscript")}:</span>
        <span className="truncate text-stone-600 dark:text-stone-300">
          {snap.state === "done" && snap.error ? snap.error : snap.text || statusLabel}
        </span>
      </div>
    </section>
  );
}
