import { useState } from "react";
import {
  checkAsrHealth,
  pickFolder,
  startVoiceEngine,
  stopVoiceEngine,
  syncKoraAsrEndpoint,
} from "../api/tauri";
import { t, type Locale, type MessageKey } from "../i18n";
import { invokeErrorMessage } from "../lib/format";
import type { AppSettings, Banner, EngineStatus, HealthStatus } from "../types";
import { Switch } from "./Switch";

export function ManagedEngineSettings({
  settings,
  engine,
  locale,
  onPersist,
  onDraft,
  onBanner,
  onEngine,
  onHealth,
}: {
  settings: AppSettings;
  engine: EngineStatus;
  locale: Locale;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
  onDraft: (partial: Partial<AppSettings>) => void;
  onBanner: (banner: Banner | null) => void;
  onEngine: (status: EngineStatus) => void;
  onHealth: (health: HealthStatus) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const [logsOpen, setLogsOpen] = useState(false);

  const syncKora = async () => {
    try {
      const url = await syncKoraAsrEndpoint();
      onBanner({ kind: "info", text: `${tx("koraSyncOk")} · ${url}` });
    } catch (error) {
      onBanner({
        kind: "error",
        text: invokeErrorMessage(error, tx("koraSyncFailed")),
      });
    }
  };

  return (
    <>
      <Switch
        checked={settings.auto_start_engine}
        label={tx("autoStartEngine")}
        onChange={(auto_start_engine) => void onPersist({ auto_start_engine })}
      />
      <div className="grid gap-3 md:grid-cols-2">
        <label className="text-xs font-semibold text-stone-500">
          {tx("repoPath")}
          <div className="mt-1 flex gap-2">
            <input
              value={settings.repo_path}
              onChange={(event) => onDraft({ repo_path: event.target.value })}
              onBlur={() => void onPersist({ repo_path: settings.repo_path })}
              className="flex-1 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
            />
            <button
              type="button"
              className="rounded-2xl border border-stone-200 px-3 text-sm font-semibold dark:border-white/10"
              onClick={async () => {
                const folder = await pickFolder();
                if (folder) await onPersist({ repo_path: folder });
              }}
            >
              {tx("browseRepo")}
            </button>
          </div>
        </label>
        <label className="text-xs font-semibold text-stone-500">
          {tx("port")}
          <input
            type="number"
            aria-label={tx("port")}
            value={settings.port}
            onChange={(event) => onDraft({ port: Number(event.target.value) || 0 })}
            onBlur={() => void onPersist({ port: settings.port })}
            className="mt-1 w-32 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
          />
        </label>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className="rounded-full bg-sky-700 px-4 py-2 text-sm font-semibold text-white"
          onClick={() => void syncKora()}
        >
          {tx("syncKora")}
        </button>
        <p className="text-xs text-stone-500">{tx("koraSyncHint")}</p>
      </div>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className="rounded-full bg-indigo-600 px-5 py-2.5 text-sm font-semibold text-white"
          onClick={async () => {
            try {
              onEngine(await startVoiceEngine());
              onHealth(await checkAsrHealth());
              setLogsOpen(true);
              onBanner(null);
            } catch (error) {
              onBanner({
                kind: "error",
                text: invokeErrorMessage(error, tx("engineStartFailed")),
              });
            }
          }}
        >
          {tx("startEngine")}
        </button>
        <button
          type="button"
          className="rounded-full border border-stone-200 px-5 py-2.5 text-sm font-semibold dark:border-white/10"
          onClick={async () => {
            try {
              onEngine(await stopVoiceEngine());
              onBanner(null);
            } catch (error) {
              onBanner({ kind: "error", text: invokeErrorMessage(error, tx("actionFailed")) });
            }
          }}
        >
          {tx("stopEngine")}
        </button>
        <button
          type="button"
          className="rounded-full border border-stone-200 px-5 py-2.5 text-sm font-semibold dark:border-white/10"
          onClick={async () => onHealth(await checkAsrHealth())}
        >
          {tx("checkHealth")}
        </button>
      </div>
      <details
        open={logsOpen}
        onToggle={(event) => setLogsOpen((event.target as HTMLDetailsElement).open)}
        className="rounded-3xl border border-stone-200/80 bg-stone-950 p-4 text-stone-100 dark:border-white/10"
      >
        <summary className="cursor-pointer text-sm font-semibold">{tx("engineLogs")}</summary>
        <pre className="mt-3 max-h-48 overflow-auto font-mono text-[11px] leading-relaxed">
          {engine.logs.length > 0 ? engine.logs.join("\n") : tx("logsEmpty")}
        </pre>
      </details>
    </>
  );
}
