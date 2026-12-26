import { cancelModelDownload } from "../api/tauri";
import { t, type Locale, type MessageKey } from "../i18n";
import { formatSizeMb, formatVram, pathsMatch } from "../lib/format";
import type {
  AppSettings,
  DownloadProgress,
  GpuInfo,
  HealthStatus,
  HubModelCard,
  ModelHubSnapshot,
} from "../types";

function tierLabel(tier: string, tx: (key: MessageKey) => string): string {
  if (tier === "pro") return tx("tierPro");
  if (tier === "fast") return tx("tierFast");
  if (tier === "specialist") return tx("tierSpecialist");
  return tx("tierLocal");
}

export function HubCatalog({
  settings,
  health,
  hub,
  gpu,
  progress,
  locale,
  switching,
  downloadingId,
  onPersist,
  onDownload,
  onSwitch,
}: {
  settings: AppSettings;
  health: HealthStatus;
  hub: ModelHubSnapshot;
  gpu: GpuInfo;
  progress: DownloadProgress | null;
  locale: Locale;
  switching: boolean;
  downloadingId: string | null;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
  onDownload: (model: HubModelCard) => void;
  onSwitch: (modelPath: string, modelName?: string | null) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const missingModel =
    !settings.model_path.trim() && !hub.models.some((model) => model.installed);
  const recommended =
    hub.models.find((model) => model.id === gpu.recommended_model_id) ??
    hub.models.find((model) => model.recommended) ??
    hub.models[0];

  return (
    <>
      <p className="text-xs font-semibold text-stone-500">
        {tx("hubRepo")} · {settings.hub_repo_id}
        {gpu.available ? ` · ${tx("gpuLabel")} ${gpu.name ?? ""} ${formatVram(gpu.vram_mb)}` : ""}
        {hub.offline_fallback ? ` · ${tx("offlineCatalog")}` : ""}
      </p>
      {missingModel && recommended ? (
        <div className="rounded-3xl border border-indigo-200 bg-indigo-50/80 p-4 dark:border-indigo-400/30 dark:bg-indigo-400/10">
          <h2 className="text-sm font-semibold">{tx("onboardingTitle")}</h2>
          <p className="mt-1 text-sm text-stone-600 dark:text-stone-300">
            {tx("onboardingHint")} {recommended.display_name}
          </p>
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <MirrorSelect
              value={settings.preferred_mirror}
              tx={tx}
              onChange={(preferred_mirror) => void onPersist({ preferred_mirror })}
            />
            <button
              type="button"
              className="rounded-full bg-indigo-600 px-4 py-2 text-sm font-semibold text-white"
              disabled={Boolean(downloadingId)}
              onClick={() => onDownload(recommended)}
            >
              {tx("download")} {recommended.display_name}
            </button>
          </div>
        </div>
      ) : (
        <MirrorSelect
          value={settings.preferred_mirror}
          tx={tx}
          onChange={(preferred_mirror) => void onPersist({ preferred_mirror })}
        />
      )}
      <ul className="grid gap-3">
        {hub.models.map((model) => {
          const active =
            model.active ||
            pathsMatch(settings.model_path, model.local_path ?? "") ||
            health.model === model.id;
          const busy = downloadingId === model.id;
          return (
            <li
              key={model.id}
              className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 dark:border-white/10 dark:bg-white/5"
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <p className="font-semibold">{model.display_name}</p>
                  <p className="mt-1 text-xs text-stone-500">
                    {tierLabel(model.tier, tx)} · {formatSizeMb(model.size_mb)} · {tx("vramNeed")}{" "}
                    {model.recommended_vram_gb} GB
                  </p>
                  {model.notes ? <p className="mt-1 text-xs text-stone-500">{model.notes}</p> : null}
                </div>
                <div className="flex flex-wrap gap-2">
                  {model.recommended ? (
                    <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-xs font-semibold text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-200">
                      {tx("recommended")}
                    </span>
                  ) : null}
                  {active ? (
                    <span className="rounded-full bg-indigo-50 px-2 py-0.5 text-xs font-semibold text-indigo-700 dark:bg-indigo-400/15 dark:text-indigo-200">
                      {tx("modelActive")}
                    </span>
                  ) : null}
                </div>
              </div>
              {busy ? (
                <div className="mt-3">
                  <div className="h-2 overflow-hidden rounded-full bg-stone-200 dark:bg-white/10">
                    <div
                      className="h-full bg-indigo-500"
                      style={{
                        width: `${Math.max(
                          0,
                          Math.min(
                            100,
                            progress?.model_id === model.id ? progress.percent : 0,
                          ),
                        )}%`,
                      }}
                    />
                  </div>
                  <p className="mt-2 text-xs text-stone-500">
                    {tx("downloading")}{" "}
                    {progress?.model_id === model.id
                      ? progress.file_name
                      : model.display_name}{" "}
                    · {(progress?.model_id === model.id ? progress.percent : 0).toFixed(0)}%
                    {progress?.model_id === model.id && progress.mirror
                      ? ` · ${progress.mirror}`
                      : ""}
                  </p>
                  <button
                    type="button"
                    className="mt-2 rounded-full border border-stone-200 px-3 py-1.5 text-xs font-semibold dark:border-white/10"
                    onClick={() => void cancelModelDownload()}
                  >
                    {tx("cancelDownload")}
                  </button>
                </div>
              ) : (
                <div className="mt-3">
                  {!model.installed ? (
                    <button
                      type="button"
                      className="rounded-full bg-indigo-600 px-4 py-2 text-sm font-semibold text-white"
                      disabled={Boolean(downloadingId)}
                      onClick={() => onDownload(model)}
                    >
                      {tx("download")}
                    </button>
                  ) : active ? null : (
                    <button
                      type="button"
                      className="rounded-full bg-stone-900 px-4 py-2 text-sm font-semibold text-white dark:bg-white dark:text-stone-900"
                      disabled={switching}
                      onClick={() => onSwitch(model.local_path ?? "", model.display_name)}
                    >
                      {switching ? tx("engineSwitching") : tx("switchModel")}
                    </button>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </>
  );
}

function MirrorSelect({
  value,
  tx,
  onChange,
}: {
  value: string;
  tx: (key: MessageKey) => string;
  onChange: (value: string) => void;
}) {
  return (
    <label className="text-xs font-semibold text-stone-500">
      {tx("mirrorLabel")}
      <select
        aria-label={tx("mirrorLabel")}
        className="ml-2 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
        value={value}
        onChange={(event) => onChange(event.target.value)}
      >
        <option value="auto">{tx("mirrorAuto")}</option>
        <option value="hf-mirror">{tx("mirrorHf")}</option>
        <option value="huggingface">{tx("mirrorOfficial")}</option>
      </select>
    </label>
  );
}
