import { useCallback, useEffect, useRef, useState } from "react";
import {
  checkAsrHealth,
  discoverVoiceEngine,
  fetchModelHub,
  getDictationState,
  getGpuInfo,
  getHistory,
  getSettings,
  getVoiceEngineStatus,
  onDownloadProgress,
  onEngine,
  onHistoryUpdated,
  onState,
  updateSettings,
} from "../api/tauri";
import { normalizeLocale, t, type Locale } from "../i18n";
import { invokeErrorMessage } from "../lib/format";
import {
  DEFAULT_SETTINGS,
  DOWN_HEALTH,
  EMPTY_DISCOVER,
  EMPTY_GPU,
  EMPTY_HUB,
  IDLE_ENGINE,
  IDLE_SNAPSHOT,
  type AppSettings,
  type Banner,
  type DiscoverResult,
  type DownloadProgress,
  type EngineStatus,
  type GpuInfo,
  type HealthStatus,
  type HistoryItem,
  type ModelHubSnapshot,
  type StateSnapshot,
} from "../types";
import { DashboardHeader } from "./DashboardHeader";
import { DictationSettingsPanel } from "./DictationSettingsPanel";
import { HistoryPanel } from "./HistoryPanel";
import { ModelHubPanel } from "./ModelHubPanel";
import { StatusHeader } from "./StatusHeader";

type TabId = "history" | "hotkeys" | "engine";

function applyTheme(theme: string) {
  const prefersDark =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches;
  const dark = theme === "dark" || (theme === "system" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
}

export function Dashboard() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [snap, setSnap] = useState<StateSnapshot>(IDLE_SNAPSHOT);
  const [health, setHealth] = useState<HealthStatus>(DOWN_HEALTH);
  const [engine, setEngine] = useState<EngineStatus>(IDLE_ENGINE);
  const [discover, setDiscover] = useState<DiscoverResult>(EMPTY_DISCOVER);
  const [hub, setHub] = useState<ModelHubSnapshot>(EMPTY_HUB);
  const [gpu, setGpu] = useState<GpuInfo>(EMPTY_GPU);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [switching, setSwitching] = useState(false);
  const [tab, setTab] = useState<TabId>("history");
  const [banner, setBanner] = useState<Banner | null>(null);
  const settingsRef = useRef(settings);
  const persistChain = useRef(Promise.resolve());
  settingsRef.current = settings;

  const locale = normalizeLocale(settings.locale) as Locale;
  const tx = useCallback((key: Parameters<typeof t>[1]) => t(locale, key), [locale]);
  const isDark = document.documentElement.classList.contains("dark") || settings.theme === "dark";

  const persist = useCallback(
    async (partial: Partial<AppSettings>) => {
      const run = persistChain.current.then(async () => {
        const next = { ...settingsRef.current, ...partial };
        try {
          const saved = await updateSettings(next);
          settingsRef.current = saved;
          setSettings(saved);
          applyTheme(saved.theme);
          setBanner(null);
          if ("preferred_mirror" in partial || "hub_repo_id" in partial) {
            setHub(await fetchModelHub());
          }
          return saved;
        } catch (error) {
          const fallback = "hotkey" in partial ? tx("hotkeyError") : tx("actionFailed");
          setBanner({ kind: "error", text: invokeErrorMessage(error, fallback) });
          return settingsRef.current;
        }
      });
      persistChain.current = run.then(
        () => undefined,
        () => undefined,
      );
      return run;
    },
    [tx],
  );

  const refreshHistory = useCallback(async () => {
    setHistory(await getHistory());
  }, []);

  const refreshEngine = useCallback(async () => {
    setEngine(await getVoiceEngineStatus());
  }, []);

  const refreshHub = useCallback(async () => {
    setDiscover(await discoverVoiceEngine());
    setHub(await fetchModelHub());
    setGpu(await getGpuInfo());
  }, []);

  useEffect(() => {
    const pending: Array<Promise<() => void>> = [];
    void (async () => {
      const loaded = await getSettings();
      setSettings(loaded);
      applyTheme(loaded.theme);
      setHistory(await getHistory());
      setSnap(await getDictationState());
      await refreshHub();
      setEngine(await getVoiceEngineStatus());
      setHealth(await checkAsrHealth());
    })();
    pending.push(onState(setSnap));
    pending.push(onHistoryUpdated(() => void refreshHistory()));
    pending.push(
      onEngine(() => {
        void refreshEngine();
        void checkAsrHealth().then(setHealth);
      }),
    );
    pending.push(
      onDownloadProgress((payload) => {
        setProgress(payload);
      }),
    );
    return () => {
      pending.forEach((promise) => {
        void promise.then((unlisten) => unlisten());
      });
    };
  }, [refreshEngine, refreshHistory, refreshHub]);

  useEffect(() => {
    if (!engine.running) {
      return;
    }
    const warming = !health.ok;
    const id = window.setInterval(() => {
      void refreshEngine();
      if (warming) {
        void checkAsrHealth().then(setHealth);
      }
    }, warming ? 1500 : 2000);
    return () => window.clearInterval(id);
  }, [engine.running, health.ok, refreshEngine]);

  return (
    <div
      data-testid="whisperflow-dashboard"
      className="min-h-screen bg-[radial-gradient(1200px_500px_at_80%_-20%,rgba(99,102,241,0.16),transparent_50%),linear-gradient(180deg,#f7f4ee,var(--color-paper))] text-stone-900 dark:bg-none dark:text-stone-100"
    >
      <div className="mx-auto flex max-w-[920px] flex-col gap-5 px-6 py-6">
        <DashboardHeader locale={locale} isDark={isDark} onPersist={persist} />

        <StatusHeader
          settings={settings}
          health={health}
          engine={engine}
          snap={snap}
          locale={locale}
          switching={switching}
          onEngine={setEngine}
          onHealth={setHealth}
          onSnap={setSnap}
          onBanner={setBanner}
        />

        {banner ? (
          <p
            role="alert"
            className={`rounded-2xl px-4 py-3 text-sm ${
              banner.kind === "error"
                ? "bg-rose-50 text-rose-700 dark:bg-rose-400/15 dark:text-rose-200"
                : "bg-sky-50 text-sky-800 dark:bg-sky-400/15 dark:text-sky-200"
            }`}
          >
            {banner.text}
          </p>
        ) : null}

        <div role="tablist" className="flex gap-1 rounded-full bg-stone-200/70 p-1 dark:bg-white/10">
          {(
            [
              ["history", tx("historyTab")],
              ["hotkeys", tx("hotkeysTab")],
              ["engine", tx("engineTab")],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={tab === id}
              className={`flex-1 rounded-full px-4 py-2 text-sm font-semibold transition ${
                tab === id
                  ? "bg-white text-stone-900 shadow-sm dark:bg-stone-900 dark:text-white"
                  : "text-stone-500"
              }`}
              onClick={() => setTab(id)}
            >
              {label}
            </button>
          ))}
        </div>

        {tab === "history" ? (
          <HistoryPanel
            history={history}
            locale={locale}
            onHistory={setHistory}
            onBanner={setBanner}
          />
        ) : null}
        {tab === "hotkeys" ? (
          <DictationSettingsPanel
            settings={settings}
            locale={locale}
            onPersist={persist}
            onDraft={(partial) =>
              setSettings((current) => {
                const next = { ...current, ...partial };
                settingsRef.current = next;
                return next;
              })
            }
            onBanner={setBanner}
          />
        ) : null}
        <div hidden={tab !== "engine"}>
          <ModelHubPanel
            settings={settings}
            health={health}
            engine={engine}
            discover={discover}
            hub={hub}
            gpu={gpu}
            progress={progress}
            locale={locale}
            switching={switching}
            onPersist={persist}
            onDraft={(partial) =>
              setSettings((current) => {
                const next = { ...current, ...partial };
                settingsRef.current = next;
                return next;
              })
            }
            onBanner={setBanner}
            onEngine={setEngine}
            onHealth={setHealth}
            onSettings={setSettings}
            onRefreshHub={refreshHub}
            onSwitching={setSwitching}
            onProgress={setProgress}
          />
        </div>
      </div>
    </div>
  );
}
