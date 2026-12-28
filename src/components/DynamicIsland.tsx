import {
  AlertCircle,
  AudioLines,
  Check,
  ChevronDown,
  ChevronUp,
  Mic,
  ShieldCheck,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  cancelDictation,
  checkAsrHealth,
  fetchModelHub,
  getDictationState,
  getHistory,
  getIslandLayout,
  getSettings,
  getVoiceEngineStatus,
  listSpeakerProfiles,
  onDownloadProgress,
  onEngine,
  onHistoryUpdated,
  onIslandMode,
  onLevel,
  onLocale,
  onState,
  setIslandMode,
  startIslandDragging,
  toggleDictation,
  updateSettings,
} from "../api/tauri";
import { normalizeLocale, t, type Locale, type MessageKey } from "../i18n";
import {
  formatElapsed,
  formatEngineError,
  invokeErrorMessage,
  padBars,
  truncate,
} from "../lib/format";
import {
  DEFAULT_ISLAND_LAYOUT,
  DEFAULT_SETTINGS,
  DOWN_HEALTH,
  EMPTY_HUB,
  IDLE_ENGINE,
  IDLE_SNAPSHOT,
  WAVEFORM_BAR_COUNT,
  type AppSettings,
  type Banner,
  type DownloadProgress,
  type EngineStatus,
  type HealthStatus,
  type HistoryItem,
  type IslandMode,
  type ModelHubSnapshot,
  type SpeakerProfile,
  type StateSnapshot,
} from "../types";
import { IslandHistoryPanel } from "./island/IslandHistoryPanel";
import { IslandSettingsPanel } from "./island/IslandSettingsPanel";
import { IslandVoicePanel } from "./island/IslandVoicePanel";

type DrawerTab = "voice" | "history" | "settings";

const DRAG_THRESHOLD_PX = 6;

function flagshipTierBadge(health: HealthStatus, settings: AppSettings): "v6" | "v5" {
  const hint = `${health.model ?? ""} ${health.model_path ?? ""} ${settings.model_path}`.toLowerCase();
  if (hint.includes("v5") || hint.includes("turbo")) {
    return "v5";
  }
  return "v6";
}

function firstSentenceSummary(text: string): string {
  const cleaned = text.replace(/\s+/g, " ").trim();
  if (!cleaned) {
    return "";
  }
  const match = cleaned.match(/^.+?[。！？.!?\n]/);
  const sentence = match ? match[0].trim() : cleaned;
  return truncate(sentence, 26);
}

export function DynamicIsland() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [snap, setSnap] = useState<StateSnapshot>(IDLE_SNAPSHOT);
  const [health, setHealth] = useState<HealthStatus>(DOWN_HEALTH);
  const [engine, setEngine] = useState<EngineStatus>(IDLE_ENGINE);
  const [hub, setHub] = useState<ModelHubSnapshot>(EMPTY_HUB);
  const [speakers, setSpeakers] = useState<SpeakerProfile[]>([]);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [islandMode, setLocalIslandMode] = useState<IslandMode>(DEFAULT_ISLAND_LAYOUT.mode);
  const [dock, setDock] = useState<"top" | "bottom">("top");
  const [tab, setTab] = useState<DrawerTab>("voice");
  const [switching, setSwitching] = useState(false);
  const [banner, setBanner] = useState<Banner | null>(null);
  const [bars, setBars] = useState<number[]>(() => padBars([]));
  const [tick, setTick] = useState(0);

  const settingsRef = useRef(settings);
  const persistChain = useRef(Promise.resolve());
  const originRef = useRef<number | null>(null);
  const pointerStartRef = useRef<{ x: number; y: number } | null>(null);
  const draggingRef = useRef(false);
  const suppressClickRef = useRef(false);
  const modeMutatedRef = useRef(false);
  settingsRef.current = settings;

  const locale = normalizeLocale(settings.locale) as Locale;
  const tx = useCallback((key: MessageKey) => t(locale, key), [locale]);

  const persist = useCallback(
    async (partial: Partial<AppSettings>) => {
      const run = persistChain.current.then(async () => {
        const latest = await getSettings();
        const next = { ...latest, ...partial };
        try {
          const saved = await updateSettings(next);
          settingsRef.current = saved;
          setSettings(saved);
          if (saved.island_dock === "bottom" || saved.island_dock === "top") {
            setDock(saved.island_dock);
          }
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
    setHub(await fetchModelHub());
  }, []);

  const refreshSpeakers = useCallback(async () => {
    setSpeakers(await listSpeakerProfiles());
  }, []);

  const expandDrawer = useCallback(() => {
    modeMutatedRef.current = true;
    setLocalIslandMode("expanded");
    void setIslandMode("expanded", true).then((layout) => {
      setLocalIslandMode(layout.mode);
      setDock(layout.dock === "bottom" ? "bottom" : "top");
    });
  }, []);

  const collapseDrawer = useCallback(() => {
    modeMutatedRef.current = true;
    setLocalIslandMode("idle");
    void setIslandMode("idle", false).then((layout) => {
      setLocalIslandMode(layout.mode);
      setDock(layout.dock === "bottom" ? "bottom" : "top");
    });
  }, []);

  useEffect(() => {
    let active = true;
    const pending: Array<Promise<() => void>> = [];

    // Load fast local state immediately — never block UI/layout behind external network calls.
    void Promise.all([
      getSettings(),
      getIslandLayout(),
      getDictationState(),
      getHistory(),
      getVoiceEngineStatus(),
    ]).then(([loaded, layout, stateSnap, items, engStatus]) => {
      if (!active) return;
      setSettings(loaded);
      settingsRef.current = loaded;
      if (!modeMutatedRef.current) {
        setLocalIslandMode(layout.mode);
      }
      setDock(
        layout.dock === "bottom" || loaded.island_dock === "bottom" ? "bottom" : "top",
      );
      setSnap(stateSnap);
      setHistory(items);
      setEngine(engStatus);
    });

    // Load slower local HTTP / HF Hub probes independently in background.
    void checkAsrHealth().then((healthStatus) => {
      if (active) setHealth(healthStatus);
    });
    void fetchModelHub().then((hubSnap) => {
      if (active) setHub(hubSnap);
    });
    void listSpeakerProfiles().then((speakerList) => {
      if (active) setSpeakers(speakerList);
    });

    pending.push(onState(setSnap));
    pending.push(onHistoryUpdated(() => void refreshHistory()));
    pending.push(
      onEngine(() => {
        void refreshEngine();
        void checkAsrHealth().then((next) => {
          setHealth(next);
          if (next.ok) {
            void refreshSpeakers();
          }
        });
      }),
    );
    pending.push(
      onLocale((nextLocale) => {
        setSettings((current) => {
          const next = { ...current, locale: nextLocale };
          settingsRef.current = next;
          return next;
        });
      }),
    );
    pending.push(
      onLevel((payload) => {
        setBars(padBars(payload.bars));
      }),
    );
    pending.push(onDownloadProgress(setProgress));
    pending.push(
      onIslandMode((layout) => {
        modeMutatedRef.current = true;
        setLocalIslandMode(layout.mode);
        const nextDock = layout.dock === "bottom" ? "bottom" : "top";
        setDock(nextDock);
        setSettings((current) => {
          if (current.island_dock === nextDock) return current;
          const next = { ...current, island_dock: nextDock };
          settingsRef.current = next;
          return next;
        });
      }),
    );

    return () => {
      active = false;
      pending.forEach((promise) => {
        void promise.then((unlisten) => unlisten());
      });
    };
  }, [refreshEngine, refreshHistory, refreshSpeakers]);

  // Refresh health & speakers whenever the drawer opens or engine warms up
  useEffect(() => {
    if (islandMode !== "expanded" && !(engine.running && !health.ok)) {
      return undefined;
    }
    if (islandMode === "expanded") {
      void refreshEngine();
      void checkAsrHealth().then(setHealth);
      void refreshSpeakers();
      void refreshHistory();
    }
    const intervalMs = engine.running && !health.ok ? 1500 : 3000;
    const id = window.setInterval(() => {
      void refreshEngine();
      void checkAsrHealth().then(setHealth);
    }, intervalMs);
    return () => window.clearInterval(id);
  }, [engine.running, health.ok, islandMode, refreshEngine, refreshHistory, refreshSpeakers]);

  // Smooth elapsed timer during recording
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

  const visualMode: IslandMode = useMemo(() => {
    if (snap.state === "recording" || snap.state === "transcribing") {
      return "active";
    }
    if (islandMode === "expanded") {
      return "expanded";
    }
    if (snap.state === "done" || snap.state === "error") {
      return "toast";
    }
    return "idle";
  }, [islandMode, snap.state]);

  // Escape collapses ONLY when the Expanded Drawer is actually active
  useEffect(() => {
    if (visualMode !== "expanded") {
      return undefined;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        collapseDrawer();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [collapseDrawer, visualMode]);

  const elapsedMs =
    snap.state === "recording" && originRef.current !== null
      ? Math.max(snap.elapsed_ms, Date.now() - originRef.current)
      : snap.elapsed_ms;
  void tick;

  const tierBadge = useMemo(() => flagshipTierBadge(health, settings), [health, settings]);
  const activeSpeaker = settings.speaker_profile.trim();

  const statusDotClass = useMemo(() => {
    if (switching || (engine.running && !health.ok)) {
      return "wf-pulse bg-indigo-400 shadow-[0_0_8px_rgba(129,140,248,0.75)]";
    }
    if (health.ok && engine.shared_instance) {
      return "wf-breathe bg-indigo-400 shadow-[0_0_8px_rgba(129,140,248,0.65)]";
    }
    if (health.ok) {
      return "wf-breathe bg-emerald-400 shadow-[0_0_8px_rgba(52,211,153,0.65)]";
    }
    return "bg-amber-400/75";
  }, [engine.running, engine.shared_instance, health.ok, switching]);

  const statusText = useMemo(() => {
    if (switching) return tx("engineSwitching");
    if (health.ok) return engine.shared_instance ? tx("islandShared") : tx("islandReady");
    if (engine.running) return tx("islandStarting");
    return tx("islandStopped");
  }, [engine.running, engine.shared_instance, health.ok, switching, tx]);

  const shellDimensions =
    visualMode === "expanded"
      ? "h-[440px] w-[380px] rounded-[28px]"
      : visualMode === "active" || visualMode === "toast"
        ? "h-[56px] w-[320px] rounded-full"
        : "wf-island-idle h-[36px] w-[156px] rounded-full";

  const handleIdlePointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || visualMode !== "idle") {
      return;
    }
    if ((event.target as HTMLElement).closest("button")) {
      return;
    }
    pointerStartRef.current = { x: event.clientX, y: event.clientY };
    draggingRef.current = false;
    suppressClickRef.current = false;
    try {
      event.currentTarget.setPointerCapture?.(event.pointerId);
    } catch {
      // Ignore in synthetic test environments
    }
  };

  const handleIdlePointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    if (!pointerStartRef.current || draggingRef.current || visualMode !== "idle") {
      return;
    }
    const dx = event.clientX - pointerStartRef.current.x;
    const dy = event.clientY - pointerStartRef.current.y;
    if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) {
      return;
    }
    draggingRef.current = true;
    suppressClickRef.current = true;
    pointerStartRef.current = null;
    try {
      event.currentTarget.releasePointerCapture?.(event.pointerId);
    } catch {
      // Ignore in synthetic test environments
    }
    // Native Win32 drag runs asynchronously; Rust WindowEvent::Moved debounces and snaps dock on release.
    void startIslandDragging().finally(() => {
      draggingRef.current = false;
    });
  };

  const handleIdlePointerUp = (event: React.PointerEvent<HTMLDivElement>) => {
    pointerStartRef.current = null;
    try {
      event.currentTarget.releasePointerCapture?.(event.pointerId);
    } catch {
      // Ignore in synthetic test environments
    }
  };

  const handleIdleClick = () => {
    if (suppressClickRef.current || draggingRef.current) {
      suppressClickRef.current = false;
      return;
    }
    expandDrawer();
  };

  const toastSummary = useMemo(() => firstSentenceSummary(snap.text), [snap.text]);

  return (
    <div
      data-testid="whisperflow-island-viewport"
      data-dock={dock}
      className={`flex h-screen w-screen justify-center ${
        dock === "bottom" ? "items-end pb-[10px]" : "items-start pt-[10px]"
      }`}
    >
      <div
        data-testid="whisperflow-island"
        data-mode={visualMode}
        className={`wf-island-surface relative flex flex-col overflow-hidden text-white ${shellDimensions}`}
      >
        {/* 1. IDLE CAPSULE (156x36) */}
        {visualMode === "idle" ? (
          <div
            role="button"
            tabIndex={0}
            aria-label={tx("islandExpand")}
            data-testid="island-idle-capsule"
            onPointerDown={handleIdlePointerDown}
            onPointerMove={handleIdlePointerMove}
            onPointerUp={handleIdlePointerUp}
            onPointerCancel={handleIdlePointerUp}
            onClick={handleIdleClick}
            onKeyDown={(event) => {
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                expandDrawer();
              }
            }}
            className="flex h-full w-full cursor-pointer items-center justify-between px-3.5"
          >
            <div className="flex items-center gap-2">
              <span
                data-testid="island-status-dot"
                title={statusText}
                className={`size-2 shrink-0 rounded-full ${statusDotClass}`}
              />
              <span
                data-testid="island-tier-badge"
                className="rounded-full bg-white/[0.08] px-2 py-0.5 font-mono text-[11px] font-semibold tracking-tight text-white/88"
              >
                {tierBadge}
              </span>
              {activeSpeaker ? (
                <ShieldCheck
                  aria-label={tx("speakerActive")}
                  className="size-3 text-emerald-300/85"
                />
              ) : null}
            </div>

            <div className="flex items-center gap-2">
              <span className="h-3 w-px bg-white/12" />
              <button
                type="button"
                aria-label={tx("startStopDictation")}
                title={settings.hotkey}
                className="flex size-6 items-center justify-center rounded-full text-white/72 transition hover:bg-white/12 hover:text-white"
                onClick={(event) => {
                  event.stopPropagation();
                  void toggleDictation().then(setSnap);
                }}
              >
                <Mic className="size-3.5" />
              </button>
            </div>
          </div>
        ) : null}

        {/* 2. ACTIVE CAPSULE (320x56 — Recording / Transcribing) */}
        {visualMode === "active" ? (
          <div
            data-testid="island-active-capsule"
            className="wf-fade-in flex h-full w-full items-center gap-2.5 px-4"
          >
            {snap.state === "recording" ? (
              <>
                <span className="wf-pulse size-2.5 shrink-0 rounded-full bg-rose-500 shadow-[0_0_10px_rgba(244,63,94,0.85)]" />
                <div className="flex min-w-0 flex-1 flex-col justify-center gap-1">
                  <div className="flex h-[22px] items-center gap-[3px]">
                    {bars.slice(0, WAVEFORM_BAR_COUNT).map((value, index) => (
                      <span
                        key={index}
                        data-testid="waveform-bar"
                        className="wf-bar w-[3.5px] rounded-full bg-gradient-to-t from-indigo-300/85 to-white"
                        style={{ height: `${Math.max(20, Math.min(100, value * 100))}%` }}
                      />
                    ))}
                  </div>
                  <div className="flex items-center gap-1.5 text-[10px] leading-none text-white/55">
                    {activeSpeaker ? (
                      <span
                        data-testid="active-speaker-badge"
                        className="inline-flex items-center gap-0.5 text-emerald-300/90"
                      >
                        <ShieldCheck className="size-2.5" />
                        {activeSpeaker}
                      </span>
                    ) : null}
                    <span className="truncate">
                      {snap.text.trim() ? truncate(snap.text, 22) : tx("islandListening")}
                    </span>
                  </div>
                </div>
                <span className="font-mono text-[11px] font-medium tabular-nums text-white/82">
                  {formatElapsed(elapsedMs)}
                </span>
                <button
                  type="button"
                  aria-label={tx("cancel")}
                  className="flex size-6 shrink-0 items-center justify-center rounded-full bg-white/[0.08] text-white/70 transition hover:bg-white/18 hover:text-white"
                  onClick={() => void cancelDictation().then(setSnap)}
                >
                  <X className="size-3.5" />
                </button>
              </>
            ) : (
              <>
                <AudioLines className="wf-spin size-4 shrink-0 text-indigo-300" />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[13px] font-medium tracking-tight text-white/94">
                    {snap.text.trim() ? truncate(snap.text, 28) : tx("transcribing")}
                  </p>
                  {activeSpeaker ? (
                    <p className="mt-0.5 flex items-center gap-1 text-[10px] text-emerald-300/85">
                      <ShieldCheck className="size-2.5" />
                      {activeSpeaker}
                    </p>
                  ) : null}
                </div>
                <span className="font-mono text-[11px] tabular-nums text-white/55">
                  {formatElapsed(elapsedMs)}
                </span>
                <button
                  type="button"
                  aria-label={tx("cancel")}
                  className="flex size-6 shrink-0 items-center justify-center rounded-full bg-white/[0.08] text-white/70 transition hover:bg-white/18 hover:text-white"
                  onClick={() => void cancelDictation().then(setSnap)}
                >
                  <X className="size-3.5" />
                </button>
              </>
            )}
          </div>
        ) : null}

        {/* 3. DONE / ERROR TOAST (320x56) */}
        {visualMode === "toast" ? (
          <div
            data-testid="island-toast-capsule"
            className="wf-fade-in flex h-full w-full items-center gap-2.5 px-4"
          >
            {snap.state === "done" ? (
              <>
                <span className="wf-pop flex size-6 shrink-0 items-center justify-center rounded-full bg-emerald-400/20 text-emerald-300">
                  <Check className="size-3.5" />
                </span>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-1.5">
                    <span className="shrink-0 text-[12.5px] font-semibold text-emerald-300">
                      {snap.pasted ? `✓ ${tx("pasted")}` : tx("done")}
                    </span>
                    {toastSummary ? (
                      <span className="truncate text-[12px] text-white/72">{toastSummary}</span>
                    ) : null}
                  </div>
                  {!snap.pasted && snap.error ? (
                    <p className="truncate text-[10.5px] text-white/55">{snap.error}</p>
                  ) : null}
                </div>
              </>
            ) : (
              <>
                <span className="wf-pop flex size-6 shrink-0 items-center justify-center rounded-full bg-rose-500/20 text-rose-300">
                  <AlertCircle className="size-3.5" />
                </span>
                <p className="min-w-0 flex-1 truncate text-[12.5px] font-medium text-rose-100">
                  {formatEngineError(snap.error || tx("error"), locale)}
                </p>
              </>
            )}
          </div>
        ) : null}

        {/* 4. EXPANDED DRAWER (380x440) */}
        {visualMode === "expanded" ? (
          <div
            data-testid="island-expanded-drawer"
            className="wf-fade-in flex h-full w-full flex-col"
          >
            {/* Header */}
            <header className="flex items-center justify-between gap-2 px-4 pb-2 pt-3.5">
              <div className="flex min-w-0 items-center gap-2">
                <span className={`size-2 shrink-0 rounded-full ${statusDotClass}`} />
                <span className="text-[13.5px] font-semibold tracking-tight text-white">
                  {tx("appName")}
                </span>
                <span className="rounded-full bg-white/[0.07] px-2 py-0.5 text-[10.5px] font-medium text-white/65">
                  {statusText}
                </span>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  aria-label={locale === "zh-CN" ? "EN" : "中"}
                  className="rounded-full bg-white/[0.07] px-2 py-1 text-[10.5px] font-semibold text-white/75 transition hover:bg-white/14 hover:text-white"
                  onClick={() =>
                    void persist({ locale: locale === "zh-CN" ? "en" : "zh-CN" })
                  }
                >
                  {locale === "zh-CN" ? tx("languageEn") : tx("languageZh")}
                </button>
                <button
                  type="button"
                  aria-label={tx("startStopDictation")}
                  className="flex size-7 items-center justify-center rounded-full bg-indigo-500/85 text-white transition hover:bg-indigo-500"
                  onClick={() => void toggleDictation().then(setSnap)}
                >
                  <Mic className="size-3.5" />
                </button>
                <button
                  type="button"
                  aria-label={tx("islandCollapse")}
                  className="flex size-7 items-center justify-center rounded-full bg-white/[0.07] text-white/65 transition hover:bg-white/14 hover:text-white"
                  onClick={collapseDrawer}
                >
                  {dock === "bottom" ? (
                    <ChevronDown className="size-4" />
                  ) : (
                    <ChevronUp className="size-4" />
                  )}
                </button>
              </div>
            </header>

            {/* Segmented Control */}
            <div
              role="tablist"
              className="mx-4 grid grid-cols-3 gap-0.5 rounded-xl bg-white/[0.06] p-0.5"
            >
              {(
                [
                  ["voice", tx("tabVoice")],
                  ["history", tx("tabHistory")],
                  ["settings", tx("tabSettings")],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={tab === id}
                  className={`rounded-[10px] py-1.5 text-[12px] font-semibold transition ${
                    tab === id
                      ? "bg-white/[0.15] text-white shadow-[0_1px_4px_rgba(0,0,0,0.45)]"
                      : "text-white/52 hover:text-white/82"
                  }`}
                  onClick={() => setTab(id)}
                >
                  {label}
                </button>
              ))}
            </div>

            {/* Banner Alert */}
            {banner ? (
              <div
                role="alert"
                className={`mx-4 mt-2 flex items-center justify-between gap-2 rounded-xl px-3 py-1.5 text-[11.5px] ${
                  banner.kind === "error"
                    ? "bg-rose-500/18 text-rose-200 ring-1 ring-rose-400/30"
                    : "bg-indigo-500/18 text-indigo-100 ring-1 ring-indigo-400/30"
                }`}
              >
                <span className="min-w-0 flex-1 truncate">{banner.text}</span>
                <button
                  type="button"
                  aria-label={tx("cancel")}
                  className="shrink-0 text-white/60 hover:text-white"
                  onClick={() => setBanner(null)}
                >
                  <X className="size-3" />
                </button>
              </div>
            ) : null}

            {/* Scrollable Body */}
            <main className="wf-scroll min-h-0 flex-1 overflow-y-auto px-4 pb-3.5 pt-2.5">
              {tab === "voice" ? (
                <IslandVoicePanel
                  settings={settings}
                  health={health}
                  engine={engine}
                  hub={hub}
                  progress={progress}
                  speakers={speakers}
                  bars={bars}
                  locale={locale}
                  switching={switching}
                  onPersist={persist}
                  onSettings={setSettings}
                  onEngine={setEngine}
                  onHealth={setHealth}
                  onSpeakers={setSpeakers}
                  onBanner={setBanner}
                  onRefreshHub={refreshHub}
                  onSwitching={setSwitching}
                  onProgress={setProgress}
                />
              ) : null}

              {tab === "history" ? (
                <IslandHistoryPanel
                  history={history}
                  locale={locale}
                  onHistory={setHistory}
                  onBanner={setBanner}
                />
              ) : null}

              {tab === "settings" ? (
                <IslandSettingsPanel
                  settings={settings}
                  engine={engine}
                  dock={dock}
                  locale={locale}
                  onPersist={persist}
                  onDraft={(partial) =>
                    setSettings((current) => {
                      const next = { ...current, ...partial };
                      settingsRef.current = next;
                      return next;
                    })
                  }
                  onSettings={setSettings}
                  onHealth={setHealth}
                  onDock={setDock}
                  onBanner={setBanner}
                  onRefreshHub={refreshHub}
                />
              ) : null}
            </main>
          </div>
        ) : null}
      </div>
    </div>
  );
}
