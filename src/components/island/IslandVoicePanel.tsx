import {
  Check,
  Download,
  Loader2,
  Mic,
  Power,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import { useMemo, useState } from "react";
import {
  cancelModelDownload,
  checkAsrHealth,
  deleteSpeakerProfile,
  downloadHubModel,
  enrollSpeakerProfile,
  getSettings,
  listSpeakerProfiles,
  startVoiceEngine,
  stopVoiceEngine,
  switchVoiceModel,
} from "../../api/tauri";
import { t, type Locale, type MessageKey } from "../../i18n";
import { formatSizeMb, formatVram, invokeErrorMessage, pathsMatch } from "../../lib/format";
import type {
  AppSettings,
  Banner,
  DownloadProgress,
  EngineStatus,
  HealthStatus,
  HubModelCard,
  ModelHubSnapshot,
  SpeakerProfile,
} from "../../types";

const FLAGSHIP_IDS = ["v6-large-v3-pro", "v5-turbo-fast"] as const;

interface FlagshipOption {
  id: (typeof FLAGSHIP_IDS)[number];
  title: string;
  subtitle: string;
  card: HubModelCard | null;
  installed: boolean;
  localPath: string | null;
  active: boolean;
  recommended: boolean;
  sizeLabel: string;
}

export function IslandVoicePanel({
  settings,
  health,
  engine,
  hub,
  progress,
  speakers,
  bars,
  locale,
  switching,
  onPersist,
  onSettings,
  onEngine,
  onHealth,
  onSpeakers,
  onBanner,
  onRefreshHub,
  onSwitching,
  onProgress,
}: {
  settings: AppSettings;
  health: HealthStatus;
  engine: EngineStatus;
  hub: ModelHubSnapshot;
  progress: DownloadProgress | null;
  speakers: SpeakerProfile[];
  bars: number[];
  locale: Locale;
  switching: boolean;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
  onSettings: (settings: AppSettings) => void;
  onEngine: (status: EngineStatus) => void;
  onHealth: (health: HealthStatus) => void;
  onSpeakers: (profiles: SpeakerProfile[]) => void;
  onBanner: (banner: Banner | null) => void;
  onRefreshHub: () => Promise<void>;
  onSwitching: (value: boolean) => void;
  onProgress: (progress: DownloadProgress | null) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const [enrollOpen, setEnrollOpen] = useState(false);
  const [enrollName, setEnrollName] = useState("owner");
  const [enrolling, setEnrolling] = useState(false);
  const [engineBusy, setEngineBusy] = useState(false);

  const flagships = useMemo<FlagshipOption[]>(() => {
    const liveHint = health.ok
      ? `${health.model ?? ""} ${health.model_path ?? ""}`.toLowerCase()
      : "";
    const pathHint = settings.model_path.toLowerCase();
    const activeId = (() => {
      if (liveHint.includes("v5") || liveHint.includes("turbo")) return "v5-turbo-fast";
      if (liveHint.includes("v6") || liveHint.includes("large-v3")) return "v6-large-v3-pro";
      const explicitCard = hub.models.find(
        (item) =>
          (item.id === "v6-large-v3-pro" || item.id === "v5-turbo-fast") &&
          (item.active || (item.local_path ? pathsMatch(settings.model_path, item.local_path) : false)),
      );
      if (explicitCard) return explicitCard.id;
      if (pathHint.includes("v5") || pathHint.includes("turbo")) return "v5-turbo-fast";
      if (pathHint.includes("v6") || pathHint.includes("large-v3")) return "v6-large-v3-pro";
      return null;
    })();
    return FLAGSHIP_IDS.map((id) => {
      const card = hub.models.find((item) => item.id === id) ?? null;
      const isV6 = id === "v6-large-v3-pro";
      const installed = Boolean(card?.installed);
      const localPath = card?.local_path ?? null;
      return {
        id,
        title: isV6 ? tx("flagshipV6Title") : tx("flagshipV5Title"),
        subtitle: isV6 ? tx("flagshipV6Sub") : tx("flagshipV5Sub"),
        card,
        installed,
        localPath,
        active: activeId === id,
        recommended: Boolean(card?.recommended),
        sizeLabel: formatSizeMb(card?.size_mb ?? (isV6 ? 1484 : 781)),
      };
    });
  }, [health.model, health.model_path, health.ok, hub.models, locale, settings.model_path]);

  const activateModel = async (option: FlagshipOption) => {
    if (switching || downloadingId || !option.localPath) {
      return;
    }
    onSwitching(true);
    try {
      const nextHealth = await switchVoiceModel(
        option.localPath,
        option.card?.display_name ?? option.title,
      );
      onHealth(nextHealth);
      onSettings(await getSettings());
      await onRefreshHub();
      onBanner(null);
    } catch (error) {
      onBanner({ kind: "error", text: invokeErrorMessage(error, tx("switchFailed")) });
    } finally {
      onSwitching(false);
    }
  };

  const downloadModel = async (option: FlagshipOption) => {
    if (downloadingId || switching) {
      return;
    }
    setDownloadingId(option.id);
    onProgress(null);
    try {
      const path = await downloadHubModel(option.id);
      await onRefreshHub();
      onSwitching(true);
      try {
        onHealth(await switchVoiceModel(path, option.card?.display_name ?? option.title));
        onSettings(await getSettings());
        await onRefreshHub();
        onBanner(null);
      } finally {
        onSwitching(false);
      }
    } catch (error) {
      const msg = invokeErrorMessage(error, tx("downloadFailed"));
      if (/cancel/i.test(msg) || msg.includes("取消")) {
        onBanner(null);
      } else {
        onBanner({ kind: "error", text: msg });
      }
    } finally {
      setDownloadingId(null);
      onProgress(null);
    }
  };

  const handleEnroll = async () => {
    if (enrolling) {
      return;
    }
    const targetName = enrollName.trim() || "owner";
    setEnrolling(true);
    onBanner(null);
    try {
      const profile = await enrollSpeakerProfile(targetName, 4);
      const updated = await listSpeakerProfiles();
      onSpeakers(updated.length > 0 ? updated : [profile]);
      onSettings(await getSettings());
      setEnrollOpen(false);
      onBanner({ kind: "info", text: `${tx("speakerEnrollSuccess")} · ${profile.name}` });
    } catch (error) {
      onBanner({
        kind: "error",
        text: invokeErrorMessage(error, tx("speakerEnrollFailed")),
      });
    } finally {
      setEnrolling(false);
    }
  };

  const handleDeleteSpeaker = async (name: string) => {
    try {
      await deleteSpeakerProfile(name);
      onSpeakers(speakers.filter((item) => item.name !== name));
      onSettings(await getSettings());
      onBanner(null);
    } catch (error) {
      onBanner({
        kind: "error",
        text: invokeErrorMessage(error, tx("speakerDeleteFailed")),
      });
    }
  };

  const handleToggleEngine = async () => {
    if (engineBusy || engine.shared_instance) {
      return;
    }
    setEngineBusy(true);
    try {
      if (engine.managed_by_self) {
        onEngine(await stopVoiceEngine());
        onHealth(await checkAsrHealth());
      } else {
        onEngine(await startVoiceEngine());
        onHealth(await checkAsrHealth());
        onSpeakers(await listSpeakerProfiles());
      }
      onBanner(null);
    } catch (error) {
      onBanner({
        kind: "error",
        text: invokeErrorMessage(error, tx("engineStartFailed")),
      });
    } finally {
      setEngineBusy(false);
    }
  };

  const portLabel = `:${settings.port || 18000}`;
  const deviceLabel = (health.device ?? "").toUpperCase();
  const vramLabel = formatVram(health.vram_mb);
  const telemetry = [deviceLabel, vramLabel !== "—" ? vramLabel : ""].filter(Boolean).join(" · ");
  const engineStateLabel = switching
    ? tx("engineSwitching")
    : health.ok
      ? engine.shared_instance
        ? tx("islandShared")
        : tx("islandReady")
      : engine.running
        ? tx("islandStarting")
        : tx("islandStopped");

  const activeSpeaker = settings.speaker_profile.trim();
  const denoiseOn = settings.denoise !== "none";

  return (
    <div className="flex flex-col gap-2.5">
      {/* Dual Flagship Models (v6 Pro & v5 Fast only) */}
      <div className="grid grid-cols-2 gap-2" data-testid="flagship-model-grid">
        {flagships.map((option) => {
          const isDownloading = downloadingId === option.id;
          const pct =
            progress?.model_id === option.id
              ? Math.max(0, Math.min(100, progress.percent))
              : 0;
          return (
            <div
              key={option.id}
              data-testid={`flagship-card-${option.id}`}
              className={`flex flex-col justify-between rounded-2xl p-3 transition ${
                option.active ? "wf-card-active" : "wf-card hover:border-white/15"
              }`}
            >
              <div className="flex items-start justify-between gap-1.5">
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5">
                    <span className="text-[13px] font-semibold tracking-tight text-white">
                      {option.title}
                    </span>
                    {option.recommended && !option.active ? (
                      <span className="rounded-full bg-emerald-400/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                        {tx("recommended")}
                      </span>
                    ) : null}
                  </div>
                  <p className="mt-0.5 text-[11px] text-white/55">{option.subtitle}</p>
                </div>
                {option.active ? (
                  <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-indigo-400/25 text-indigo-200">
                    <Check className="size-3" />
                  </span>
                ) : null}
              </div>

              <div className="mt-2.5 flex items-center justify-between gap-1.5">
                <span className="font-mono text-[10px] tabular-nums text-white/40">
                  {option.sizeLabel}
                </span>
                {isDownloading ? (
                  <button
                    type="button"
                    className="inline-flex items-center gap-1 rounded-full bg-white/10 px-2 py-0.5 text-[10px] font-medium text-white/80 hover:bg-white/15"
                    onClick={() => void cancelModelDownload()}
                  >
                    <X className="size-2.5" />
                    {pct.toFixed(0)}%
                  </button>
                ) : option.active ? (
                  <span className="text-[10px] font-medium text-indigo-200">
                    {tx("activeBadgeShort")}
                  </span>
                ) : option.installed ? (
                  <button
                    type="button"
                    disabled={switching}
                    aria-label={`${tx("switchModel")} ${option.title}`}
                    className="inline-flex items-center gap-1 rounded-full bg-white/12 px-2.5 py-1 text-[11px] font-medium text-white transition hover:bg-white/20 disabled:opacity-50"
                    onClick={() => void activateModel(option)}
                  >
                    {switching ? <Loader2 className="wf-spin size-3" /> : null}
                    {tx("switchModel")}
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={Boolean(downloadingId) || switching}
                    aria-label={`${tx("download")} ${option.title}`}
                    className="inline-flex items-center gap-1 rounded-full bg-indigo-500/85 px-2.5 py-1 text-[11px] font-medium text-white transition hover:bg-indigo-500 disabled:opacity-50"
                    onClick={() => void downloadModel(option)}
                  >
                    <Download className="size-3" />
                    {tx("download")}
                  </button>
                )}
              </div>

              {isDownloading ? (
                <div className="mt-2 h-1 overflow-hidden rounded-full bg-white/10">
                  <div
                    className="h-full rounded-full bg-indigo-400 transition-[width] duration-150"
                    style={{ width: `${pct}%` }}
                  />
                </div>
              ) : null}
            </div>
          );
        })}
      </div>

      {/* Voiceprint Filter & Quick Enroll */}
      <div className="wf-card rounded-2xl p-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-1.5">
            <ShieldCheck
              className={`size-3.5 ${activeSpeaker ? "text-emerald-400" : "text-white/45"}`}
            />
            <span className="text-[12px] font-semibold text-white/90">
              {tx("speakerFilterTitle")}
            </span>
            {activeSpeaker ? (
              <span className="rounded-full bg-emerald-400/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                {activeSpeaker}
              </span>
            ) : null}
          </div>
          <button
            type="button"
            disabled={enrolling}
            className="inline-flex items-center gap-1 rounded-full bg-white/8 px-2.5 py-1 text-[11px] font-medium text-white/85 transition hover:bg-white/15 disabled:opacity-50"
            onClick={() => setEnrollOpen((open) => !open)}
          >
            <Mic className="size-3 text-indigo-300" />
            {tx("speakerEnrollBtn")}
          </button>
        </div>

        <div className="mt-2 flex flex-wrap gap-1.5">
          <button
            type="button"
            className={`rounded-full px-2.5 py-1 text-[11px] font-medium transition ${
              !activeSpeaker
                ? "bg-white text-slate-950"
                : "bg-white/[0.06] text-white/65 hover:bg-white/12 hover:text-white"
            }`}
            onClick={() => void onPersist({ speaker_profile: "" })}
          >
            {tx("speakerAllVoices")}
          </button>
          {speakers.map((profile) => {
            const selected = activeSpeaker === profile.name;
            return (
              <div
                key={profile.name}
                className={`inline-flex items-center rounded-full text-[11px] font-medium transition ${
                  selected
                    ? "bg-emerald-400/20 text-emerald-200 ring-1 ring-emerald-400/40"
                    : "bg-white/[0.06] text-white/75 hover:bg-white/12"
                }`}
              >
                <button
                  type="button"
                  className="px-2.5 py-1"
                  onClick={() => void onPersist({ speaker_profile: profile.name })}
                >
                  {profile.name}
                </button>
                <button
                  type="button"
                  aria-label={`${tx("delete")} ${profile.name}`}
                  className="pr-2 text-white/40 hover:text-rose-300"
                  onClick={() => void handleDeleteSpeaker(profile.name)}
                >
                  <Trash2 className="size-2.5" />
                </button>
              </div>
            );
          })}
        </div>

        {enrollOpen ? (
          <div className="mt-2.5 rounded-xl bg-black/30 p-2.5 ring-1 ring-white/10">
            <p className="text-[11px] text-white/55">{tx("speakerEnrollHint")}</p>
            <div className="mt-2 flex items-center gap-1.5">
              <input
                aria-label={tx("speakerNamePlaceholder")}
                placeholder={tx("speakerNamePlaceholder")}
                value={enrollName}
                disabled={enrolling}
                onChange={(event) => setEnrollName(event.target.value)}
                className="wf-field min-w-0 flex-1 rounded-lg px-2.5 py-1.5 text-[12px]"
              />
              <button
                type="button"
                disabled={enrolling}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-indigo-500 px-3 py-1.5 text-[11px] font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-60"
                onClick={() => void handleEnroll()}
              >
                {enrolling ? (
                  <>
                    <span className="wf-pulse size-2 rounded-full bg-rose-300" />
                    {tx("speakerEnrolling")}
                  </>
                ) : (
                  <>
                    <Mic className="size-3" />
                    {tx("speakerEnrollStart")}
                  </>
                )}
              </button>
            </div>
            {enrolling ? (
              <div className="mt-2 flex h-4 items-center justify-center gap-[3px]">
                {bars.slice(0, 12).map((value, index) => (
                  <span
                    key={index}
                    className="wf-bar w-[3px] rounded-full bg-indigo-300/90"
                    style={{ height: `${Math.max(22, Math.min(100, value * 100))}%` }}
                  />
                ))}
              </div>
            ) : null}
          </div>
        ) : null}
      </div>

      {/* Spectral Denoise Toggle */}
      <div className="wf-card flex items-center justify-between rounded-2xl px-3 py-2.5">
        <div className="flex items-center gap-2">
          <Sparkles className={`size-3.5 ${denoiseOn ? "text-indigo-300" : "text-white/40"}`} />
          <span className="text-[12px] font-medium text-white/90">{tx("denoiseToggle")}</span>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={denoiseOn}
          aria-label={tx("denoiseToggle")}
          className={`relative h-5 w-9 rounded-full transition-colors ${
            denoiseOn ? "bg-emerald-500" : "bg-white/15"
          }`}
          onClick={() => void onPersist({ denoise: denoiseOn ? "none" : "spectral" })}
        >
          <span
            className={`absolute top-0.5 size-4 rounded-full bg-white shadow-sm transition-[left] duration-150 ${
              denoiseOn ? "left-[18px]" : "left-0.5"
            }`}
          />
        </button>
      </div>

      {/* Local Voice Engine :18000 Status & Control */}
      <div className="wf-card flex items-center justify-between gap-2 rounded-2xl px-3 py-2.5">
        <div className="min-w-0">
          <div className="flex items-center gap-1.5">
            <span
              className={`size-2 shrink-0 rounded-full ${
                switching || (engine.running && !health.ok)
                  ? "wf-pulse bg-indigo-400"
                  : health.ok
                    ? engine.shared_instance
                      ? "bg-indigo-400"
                      : "bg-emerald-400"
                    : "bg-amber-400/75"
              }`}
            />
            <span className="truncate text-[12px] font-medium text-white/90">
              {tx("engineLocalTitle")}
            </span>
            <span className="font-mono text-[10px] text-white/45">{portLabel}</span>
          </div>
          <p className="mt-0.5 truncate text-[11px] text-white/50">
            {engineStateLabel}
            {telemetry ? ` · ${telemetry}` : ""}
            {engine.shared_instance ? ` · ${tx("engineSharedHint")}` : ""}
          </p>
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            aria-label={tx("checkHealth")}
            className="flex size-7 items-center justify-center rounded-full bg-white/[0.06] text-white/60 transition hover:bg-white/12 hover:text-white"
            onClick={() => {
              void checkAsrHealth().then(onHealth);
              void listSpeakerProfiles().then(onSpeakers);
            }}
          >
            <RefreshCw className="size-3.5" />
          </button>
          {engine.shared_instance ? (
            <span className="rounded-full bg-indigo-400/15 px-2.5 py-1 text-[10px] font-medium text-indigo-200">
              {tx("islandShared")}
            </span>
          ) : (
            <button
              type="button"
              disabled={engineBusy || settings.asr_mode === "external"}
              className={`inline-flex items-center gap-1 rounded-full px-3 py-1 text-[11px] font-semibold transition disabled:opacity-50 ${
                engine.managed_by_self
                  ? "bg-white/10 text-white/85 hover:bg-rose-500/25 hover:text-rose-200"
                  : "bg-white text-slate-950 hover:bg-white/90"
              }`}
              onClick={() => void handleToggleEngine()}
            >
              {engineBusy ? (
                <Loader2 className="wf-spin size-3" />
              ) : (
                <Power className="size-3" />
              )}
              {engine.managed_by_self ? tx("stopEngine") : tx("startEngine")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
