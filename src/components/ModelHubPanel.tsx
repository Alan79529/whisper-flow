import { useEffect, useRef, useState } from "react";
import {
  checkAsrHealth,
  downloadHubModel,
  getSettings,
  pickFolder,
  switchVoiceModel,
  syncKoraAsrEndpoint,
} from "../api/tauri";
import { t, type Locale, type MessageKey } from "../i18n";
import {
  formatSizeMb,
  invokeErrorMessage,
  pathsMatch,
} from "../lib/format";
import type {
  AppSettings,
  Banner,
  DiscoverResult,
  DownloadProgress,
  EngineStatus,
  GpuInfo,
  HealthStatus,
  HubModelCard,
  ModelHubSnapshot,
} from "../types";
import { HubCatalog } from "./HubCatalog";
import { ManagedEngineSettings } from "./ManagedEngineSettings";

type SetupMode = "hub" | "local" | "external";

function tierLabel(tier: string, tx: (key: MessageKey) => string): string {
  if (tier === "pro") return tx("tierPro");
  if (tier === "fast") return tx("tierFast");
  if (tier === "specialist") return tx("tierSpecialist");
  return tx("tierLocal");
}

export function ModelHubPanel({
  settings,
  health,
  engine,
  discover,
  hub,
  gpu,
  progress,
  locale,
  switching,
  onPersist,
  onDraft,
  onBanner,
  onEngine,
  onHealth,
  onSettings,
  onRefreshHub,
  onSwitching,
  onProgress,
}: {
  settings: AppSettings;
  health: HealthStatus;
  engine: EngineStatus;
  discover: DiscoverResult;
  hub: ModelHubSnapshot;
  gpu: GpuInfo;
  progress: DownloadProgress | null;
  locale: Locale;
  switching: boolean;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
  onDraft: (partial: Partial<AppSettings>) => void;
  onBanner: (banner: Banner | null) => void;
  onEngine: (status: EngineStatus) => void;
  onHealth: (health: HealthStatus) => void;
  onSettings: (settings: AppSettings) => void;
  onRefreshHub: () => Promise<void>;
  onSwitching: (value: boolean) => void;
  onProgress: (progress: DownloadProgress | null) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const [setup, setSetup] = useState<SetupMode>(
    settings.asr_mode === "external" ? "external" : "hub",
  );
  const [externalUrl, setExternalUrl] = useState(settings.asr_server_url);
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const downloadingRef = useRef(false);

  useEffect(() => {
    setExternalUrl(settings.asr_server_url);
    if (settings.asr_mode === "external") {
      setSetup("external");
    }
  }, [settings.asr_mode, settings.asr_server_url]);

  const activate = async (modelPath: string, modelName?: string | null) => {
    onSwitching(true);
    try {
      onHealth(await switchVoiceModel(modelPath, modelName));
      onSettings(await getSettings());
      await onRefreshHub();
      onBanner(null);
    } catch (error) {
      onBanner({ kind: "error", text: invokeErrorMessage(error, tx("switchFailed")) });
    } finally {
      onSwitching(false);
    }
  };

  const download = async (model: HubModelCard) => {
    if (downloadingRef.current) {
      return;
    }
    downloadingRef.current = true;
    setDownloadingId(model.id);
    onProgress(null);
    try {
      const path = await downloadHubModel(model.id);
      await onRefreshHub();
      await activate(path, model.display_name);
    } catch (error) {
      const message = invokeErrorMessage(error, tx("downloadFailed"));
      if (/cancel/i.test(message) || message.includes("取消")) {
        onBanner(null);
      } else {
        onBanner({ kind: "error", text: message });
      }
    } finally {
      downloadingRef.current = false;
      setDownloadingId(null);
      onProgress(null);
    }
  };

  const managed = (
    <ManagedEngineSettings
      settings={settings}
      engine={engine}
      locale={locale}
      onPersist={onPersist}
      onDraft={onDraft}
      onBanner={onBanner}
      onEngine={onEngine}
      onHealth={onHealth}
    />
  );

  return (
    <section role="tabpanel" className="flex flex-col gap-4">
      <div className="flex gap-1 rounded-full bg-stone-200/70 p-1 dark:bg-white/10">
        {(
          [
            ["hub", tx("setupHub")],
            ["local", tx("setupLocal")],
            ["external", tx("setupExternal")],
          ] as const
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            className={`flex-1 rounded-full px-3 py-2 text-sm font-semibold ${
              setup === id ? "bg-white shadow-sm dark:bg-stone-900" : "text-stone-500"
            }`}
            onClick={() => {
              setSetup(id);
              void onPersist({ asr_mode: id === "external" ? "external" : "managed" });
            }}
          >
            {label}
          </button>
        ))}
      </div>

      {setup === "hub" ? (
        <>
          <HubCatalog
            settings={settings}
            health={health}
            hub={hub}
            gpu={gpu}
            progress={progress}
            locale={locale}
            switching={switching}
            downloadingId={downloadingId}
            onPersist={onPersist}
            onDownload={(model) => void download(model)}
            onSwitch={(path, name) => void activate(path, name)}
          />
          {managed}
        </>
      ) : null}

      {setup === "local" ? (
        <>
          <ul aria-label={tx("discoveredModels")} className="grid gap-2">
            {discover.models.map((model) => (
              <li key={model.path}>
                <button
                  type="button"
                  className={`flex w-full items-center justify-between rounded-2xl border px-4 py-3 text-left ${
                    pathsMatch(settings.model_path, model.path)
                      ? "border-indigo-400 bg-indigo-50 dark:bg-indigo-400/10"
                      : "border-stone-200 bg-white dark:border-white/10 dark:bg-white/5"
                  }`}
                  disabled={switching}
                  onClick={() => void activate(model.path, model.name)}
                >
                  <span>
                    <span className="block font-semibold">{model.name}</span>
                    <span className="block text-xs text-stone-500">
                      {tierLabel(model.tier, tx)} · {formatSizeMb(model.size_mb)}
                    </span>
                  </span>
                  {model.recommended ? (
                    <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-xs font-semibold text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-200">
                      {tx("recommended")}
                    </span>
                  ) : null}
                </button>
              </li>
            ))}
          </ul>
          <label className="text-xs font-semibold text-stone-500">
            {tx("modelFolder")}
            <div className="mt-1 flex gap-2">
              <input
                readOnly
                value={settings.model_path}
                className="flex-1 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
              />
              <button
                type="button"
                className="rounded-2xl border border-stone-200 px-3 text-sm font-semibold dark:border-white/10"
                disabled={switching}
                onClick={async () => {
                  const folder = await pickFolder();
                  if (folder) await activate(folder);
                }}
              >
                {tx("browseModel")}
              </button>
            </div>
          </label>
          {managed}
        </>
      ) : null}

      {setup === "external" ? (
        <>
          <label className="text-xs font-semibold text-stone-500">
            {tx("asrUrl")}
            <div className="mt-1 flex gap-2">
              <input
                value={externalUrl}
                onChange={(event) => setExternalUrl(event.target.value)}
                className="flex-1 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
              />
              <button
                type="button"
                className="rounded-2xl bg-stone-900 px-4 py-2 text-sm font-semibold text-white dark:bg-white dark:text-stone-900"
                onClick={async () => {
                  await onPersist({ asr_mode: "external", asr_server_url: externalUrl });
                  onHealth(await checkAsrHealth());
                }}
              >
                {tx("saveAndHealth")}
              </button>
            </div>
          </label>
          <p className="text-xs text-stone-500">{tx("koraSyncHint")}</p>
          <button
            type="button"
            className="w-fit rounded-full bg-sky-700 px-4 py-2 text-sm font-semibold text-white"
            onClick={async () => {
              try {
                const url = await syncKoraAsrEndpoint();
                onBanner({ kind: "info", text: `${tx("koraSyncOk")} · ${url}` });
              } catch (error) {
                onBanner({
                  kind: "error",
                  text: invokeErrorMessage(error, tx("koraSyncFailed")),
                });
              }
            }}
          >
            {tx("syncKora")}
          </button>
        </>
      ) : null}
    </section>
  );
}
