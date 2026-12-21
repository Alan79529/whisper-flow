import {
  Check,
  Copy,
  Moon,
  Sun,
  Trash2,
  AudioLines,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  checkAsrHealth,
  checkKoraGlossary,
  clearHistory,
  copyToClipboard,
  deleteHistoryItem,
  discoverVoiceEngine,
  getDictationState,
  getHistory,
  getSettings,
  getVoiceEngineStatus,
  onEngine,
  onHistoryUpdated,
  onState,
  pickFolder,
  sendHistoryFeedback,
  startVoiceEngine,
  stopVoiceEngine,
  toggleDictation,
  updateSettings,
} from "../api/tauri";
import { normalizeLocale, t, type Locale } from "../i18n";
import {
  correctionDraft,
  formatDuration,
  formatEngineError,
  formatLatency,
  formatTimestamp,
  invokeErrorMessage,
} from "../lib/format";
import {
  APP_VERSION,
  DEFAULT_SETTINGS,
  DOWN_HEALTH,
  EMPTY_DISCOVER,
  HOTKEY_PRESETS,
  IDLE_ENGINE,
  IDLE_SNAPSHOT,
  type AppSettings,
  type DiscoverResult,
  type EngineStatus,
  type HealthStatus,
  type HistoryItem,
  type StateSnapshot,
} from "../types";

type TabId = "history" | "hotkeys" | "engine";
type Banner = { kind: "error" | "info"; text: string };

function applyTheme(theme: string) {
  const prefersDark =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches;
  const dark = theme === "dark" || (theme === "system" && prefersDark);
  document.documentElement.classList.toggle("dark", dark);
}

function Switch({
  checked,
  label,
  onChange,
}: {
  checked: boolean;
  label: string;
  onChange: (next: boolean) => void;
}) {
  return (
    <label className="flex items-center justify-between gap-4 rounded-2xl border border-stone-200/80 bg-white/70 px-4 py-3 dark:border-white/10 dark:bg-white/5">
      <span className="text-sm font-medium">{label}</span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        className={`relative h-6 w-11 rounded-full transition ${
          checked ? "bg-indigo-500" : "bg-stone-300 dark:bg-white/15"
        }`}
        onClick={() => onChange(!checked)}
      >
        <span
          className={`absolute top-0.5 size-5 rounded-full bg-white shadow transition ${
            checked ? "left-[22px]" : "left-0.5"
          }`}
        />
      </button>
    </label>
  );
}

export function Dashboard() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [history, setHistory] = useState<HistoryItem[]>([]);
  const [snap, setSnap] = useState<StateSnapshot>(IDLE_SNAPSHOT);
  const [health, setHealth] = useState<HealthStatus>(DOWN_HEALTH);
  const [engine, setEngine] = useState<EngineStatus>(IDLE_ENGINE);
  const [discover, setDiscover] = useState<DiscoverResult>(EMPTY_DISCOVER);
  const [tab, setTab] = useState<TabId>("history");
  const [query, setQuery] = useState("");
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [hotkeyDraft, setHotkeyDraft] = useState(DEFAULT_SETTINGS.hotkey);
  const [banner, setBanner] = useState<Banner | null>(null);
  const [glossary, setGlossary] = useState("");
  const [externalUrl, setExternalUrl] = useState(DEFAULT_SETTINGS.asr_server_url);
  const [logsOpen, setLogsOpen] = useState(false);

  const locale = normalizeLocale(settings.locale) as Locale;
  const tx = useCallback((key: Parameters<typeof t>[1]) => t(locale, key), [locale]);
  const isDark = document.documentElement.classList.contains("dark") || settings.theme === "dark";

  const persist = useCallback(async (partial: Partial<AppSettings>) => {
    const next = { ...settings, ...partial };
    try {
      const saved = await updateSettings(next);
      setSettings(saved);
      setHotkeyDraft(saved.hotkey);
      setExternalUrl(saved.asr_server_url);
      applyTheme(saved.theme);
      setBanner(null);
      return saved;
    } catch (error) {
      const fallback = "hotkey" in partial ? tx("hotkeyError") : tx("actionFailed");
      setBanner({ kind: "error", text: invokeErrorMessage(error, fallback) });
      throw error;
    }
  }, [settings, tx]);

  const refreshHistory = useCallback(async () => {
    setHistory(await getHistory());
  }, []);

  const refreshEngine = useCallback(async () => {
    setEngine(await getVoiceEngineStatus());
  }, []);

  useEffect(() => {
    const pending: Array<Promise<() => void>> = [];
    void (async () => {
      const loaded = await getSettings();
      setSettings(loaded);
      setHotkeyDraft(loaded.hotkey);
      setExternalUrl(loaded.asr_server_url);
      applyTheme(loaded.theme);
      setHistory(await getHistory());
      setSnap(await getDictationState());
      setDiscover(await discoverVoiceEngine());
      setEngine(await getVoiceEngineStatus());
      setHealth(await checkAsrHealth());
    })();
    pending.push(onState(setSnap));
    pending.push(
      onHistoryUpdated(() => {
        void refreshHistory();
      }),
    );
    pending.push(
      onEngine(() => {
        void refreshEngine();
        void checkAsrHealth().then(setHealth);
      }),
    );
    return () => {
      pending.forEach((promise) => {
        void promise.then((unlisten) => unlisten());
      });
    };
  }, [refreshEngine, refreshHistory]);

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

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) {
      return history;
    }
    return history.filter((item) =>
      [item.text, item.edited_text, item.model].join(" ").toLowerCase().includes(q),
    );
  }, [history, query]);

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

  return (
    <div
      data-testid="whisperflow-dashboard"
      className="min-h-screen bg-[radial-gradient(1200px_500px_at_80%_-20%,rgba(99,102,241,0.16),transparent_50%),linear-gradient(180deg,#f7f4ee,var(--color-paper))] text-stone-900 dark:bg-none dark:text-stone-100"
    >
      <div className="mx-auto flex max-w-[920px] flex-col gap-5 px-6 py-6">
        <header className="flex items-center justify-between gap-4">
          <div>
            <p className="text-[11px] font-semibold uppercase tracking-[0.22em] text-indigo-500">
              {tx("appName")}
            </p>
            <h1 className="text-2xl font-semibold tracking-tight">v{APP_VERSION}</h1>
          </div>
          <div className="flex items-center gap-2">
            <div className="flex overflow-hidden rounded-full border border-stone-200 bg-white/80 p-0.5 text-xs font-semibold dark:border-white/10 dark:bg-white/5">
              <button
                type="button"
                aria-pressed={locale === "zh-CN"}
                className={`rounded-full px-3 py-1.5 ${locale === "zh-CN" ? "bg-stone-900 text-white dark:bg-white dark:text-stone-900" : "text-stone-500"}`}
                onClick={() => void persist({ locale: "zh-CN" })}
              >
                {tx("languageZh")}
              </button>
              <button
                type="button"
                aria-pressed={locale === "en"}
                className={`rounded-full px-3 py-1.5 ${locale === "en" ? "bg-stone-900 text-white dark:bg-white dark:text-stone-900" : "text-stone-500"}`}
                onClick={() => void persist({ locale: "en" })}
              >
                {tx("languageEn")}
              </button>
            </div>
            <button
              type="button"
              aria-label={isDark ? tx("themeLight") : tx("themeDark")}
              className="rounded-full border border-stone-200 bg-white/80 p-2 dark:border-white/10 dark:bg-white/5"
              onClick={() => void persist({ theme: isDark ? "light" : "dark" })}
            >
              {isDark ? <Sun className="size-4" /> : <Moon className="size-4" />}
            </button>
          </div>
        </header>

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
                health.ok
                  ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-200"
                  : engine.running
                    ? "animate-pulse bg-indigo-50 text-indigo-700 dark:bg-indigo-400/15 dark:text-indigo-200"
                    : "bg-amber-50 text-amber-800 dark:bg-amber-400/15 dark:text-amber-200"
              }`}
            >
              {health.ok
                ? tx("engineHealthy")
                : engine.running
                  ? tx("engineStarting")
                  : tx("engineWarm")}
            </span>
            {!health.ok && !engine.running && settings.asr_mode === "managed" ? (
              <button
                type="button"
                className="rounded-full bg-indigo-600 px-3 py-1 text-xs font-semibold text-white shadow-sm hover:bg-indigo-500"
                onClick={() => {
                  void (async () => {
                    try {
                      const status = await startVoiceEngine();
                      setEngine(status);
                      setHealth(await checkAsrHealth());
                      setBanner(null);
                    } catch (error) {
                      setBanner({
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
            <span className="rounded-full bg-sky-50 px-3 py-1 text-xs font-semibold text-sky-800 dark:bg-sky-400/15 dark:text-sky-200">
              {settings.kora_glossary_enabled ? tx("koraOn") : tx("koraOff")} · {settings.kora_server_url}
            </span>
            <button
              type="button"
              className="ml-auto rounded-full bg-indigo-600 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-indigo-500"
              onClick={() => {
                void toggleDictation().then(setSnap);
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
          <section role="tabpanel" className="flex flex-col gap-4">
            <div className="flex gap-3">
              <input
                aria-label={tx("searchHistory")}
                placeholder={tx("searchHistory")}
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                className="flex-1 rounded-2xl border border-stone-200 bg-white px-4 py-2.5 text-sm outline-none focus:border-indigo-400 dark:border-white/10 dark:bg-white/5"
              />
              <button
                type="button"
                className="rounded-2xl border border-stone-200 px-4 py-2 text-sm font-semibold hover:bg-white dark:border-white/10"
                onClick={() => {
                  void clearHistory().then(() => setHistory([]));
                }}
              >
                {tx("clearHistory")}
              </button>
            </div>
            {filtered.length === 0 ? (
              <p className="rounded-3xl border border-dashed border-stone-300 px-4 py-10 text-center text-sm text-stone-500 dark:border-white/10">
                {tx("noHistory")}
              </p>
            ) : (
              filtered.map((item) => (
                <article
                  key={item.id}
                  className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 shadow-sm dark:border-white/10 dark:bg-white/5"
                >
                  <div className="flex flex-wrap items-center gap-2 text-xs text-stone-500">
                    <span>{formatTimestamp(item.created_at, locale)}</span>
                    <span>
                      {tx("duration")} {formatDuration(item.duration_ms)}
                    </span>
                    <span>
                      {tx("latency")} {formatLatency(item.latency_ms)}
                    </span>
                    {item.model ? (
                      <span className="rounded-full bg-stone-100 px-2 py-0.5 font-medium dark:bg-white/10">
                        {item.model}
                      </span>
                    ) : null}
                    {item.pasted ? (
                      <span className="rounded-full bg-emerald-50 px-2 py-0.5 font-semibold text-emerald-700 dark:bg-emerald-400/15 dark:text-emerald-200">
                        {tx("pasted")}
                      </span>
                    ) : null}
                    {item.feedback_sent ? (
                      <span className="rounded-full bg-indigo-50 px-2 py-0.5 font-semibold text-indigo-700 dark:bg-indigo-400/15 dark:text-indigo-200">
                        {tx("m4Sent")}
                      </span>
                    ) : null}
                  </div>
                  <p className="mt-2 text-[15px] leading-relaxed">{item.text}</p>
                  <label className="mt-3 block text-xs font-semibold text-stone-500">
                    {tx("correctEditor")}
                    <textarea
                      aria-label={tx("correctEditor")}
                      className="mt-1 w-full rounded-2xl border border-stone-200 bg-stone-50 px-3 py-2 text-sm outline-none focus:border-indigo-400 dark:border-white/10 dark:bg-black/30"
                      rows={2}
                      value={correctionDraft(item, drafts[item.id])}
                      onChange={(event) =>
                        setDrafts((current) => ({ ...current, [item.id]: event.target.value }))
                      }
                    />
                  </label>
                  <div className="mt-3 flex flex-wrap gap-2">
                    <button
                      type="button"
                      className="inline-flex items-center gap-1 rounded-full border border-stone-200 px-3 py-1.5 text-xs font-semibold dark:border-white/10"
                      onClick={() => void copyToClipboard(item.edited_text || item.text)}
                    >
                      <Copy className="size-3.5" />
                      {tx("copy")}
                    </button>
                    <button
                      type="button"
                      className="inline-flex items-center gap-1 rounded-full bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white"
                      onClick={async () => {
                        const corrected = correctionDraft(item, drafts[item.id]).trim();
                        try {
                          await sendHistoryFeedback(item.id, corrected);
                          setHistory((items) =>
                            items.map((row) =>
                              row.id === item.id
                                ? { ...row, edited_text: corrected, feedback_sent: true }
                                : row,
                            ),
                          );
                          setBanner(null);
                        } catch (error) {
                          setBanner({
                            kind: "error",
                            text: invokeErrorMessage(error, tx("m4Failed")),
                          });
                        }
                      }}
                    >
                      <Check className="size-3.5" />
                      {tx("sendM4")}
                    </button>
                    <button
                      type="button"
                      className="inline-flex items-center gap-1 rounded-full border border-rose-200 px-3 py-1.5 text-xs font-semibold text-rose-600 dark:border-rose-400/30"
                      onClick={() => {
                        void deleteHistoryItem(item.id).then(() =>
                          setHistory((items) => items.filter((row) => row.id !== item.id)),
                        );
                      }}
                    >
                      <Trash2 className="size-3.5" />
                      {tx("delete")}
                    </button>
                  </div>
                </article>
              ))
            )}
          </section>
        ) : null}

        {tab === "hotkeys" ? (
          <section role="tabpanel" className="flex flex-col gap-4">
            <div className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 dark:border-white/10 dark:bg-white/5">
              <h2 className="text-sm font-semibold">{tx("globalHotkey")}</h2>
              <div className="mt-3 flex flex-wrap gap-2">
                {HOTKEY_PRESETS.map((preset) => (
                  <button
                    key={preset}
                    type="button"
                    className={`rounded-full px-3 py-1.5 text-sm font-semibold ${
                      hotkeyDraft === preset
                        ? "bg-stone-900 text-white dark:bg-white dark:text-stone-900"
                        : "bg-stone-100 dark:bg-white/10"
                    }`}
                    onClick={() => setHotkeyDraft(preset)}
                  >
                    {preset}
                  </button>
                ))}
              </div>
              <div className="mt-3 flex gap-2">
                <input
                  aria-label={tx("customHotkey")}
                  value={hotkeyDraft}
                  onChange={(event) => setHotkeyDraft(event.target.value)}
                  className="flex-1 rounded-2xl border border-stone-200 bg-white px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                />
                <button
                  type="button"
                  className="rounded-2xl bg-indigo-600 px-4 py-2 text-sm font-semibold text-white"
                  onClick={() => {
                    void persist({ hotkey: hotkeyDraft }).catch(() => undefined);
                  }}
                >
                  {tx("saveHotkey")}
                </button>
              </div>
            </div>

            <div className="grid gap-3 md:grid-cols-2">
              <button
                type="button"
                className={`rounded-3xl border p-4 text-left ${
                  settings.trigger_mode === "toggle"
                    ? "border-indigo-400 bg-indigo-50 dark:bg-indigo-400/10"
                    : "border-stone-200 bg-white dark:border-white/10 dark:bg-white/5"
                }`}
                onClick={() => void persist({ trigger_mode: "toggle" })}
              >
                <p className="font-semibold">{tx("toggleModeTitle")}</p>
                <p className="mt-1 text-sm text-stone-500">{tx("toggleModeHint")}</p>
              </button>
              <button
                type="button"
                className={`rounded-3xl border p-4 text-left ${
                  settings.trigger_mode === "push_to_talk"
                    ? "border-indigo-400 bg-indigo-50 dark:bg-indigo-400/10"
                    : "border-stone-200 bg-white dark:border-white/10 dark:bg-white/5"
                }`}
                onClick={() => void persist({ trigger_mode: "push_to_talk" })}
              >
                <p className="font-semibold">{tx("pttModeTitle")}</p>
                <p className="mt-1 text-sm text-stone-500">{tx("pttModeHint")}</p>
              </button>
            </div>

            <Switch
              checked={settings.auto_paste}
              label={tx("autoPaste")}
              onChange={(auto_paste) => void persist({ auto_paste })}
            />
            <Switch
              checked={settings.restore_clipboard}
              label={tx("restoreClipboard")}
              onChange={(restore_clipboard) => void persist({ restore_clipboard })}
            />
            <label className="block rounded-2xl border border-stone-200/80 bg-white/70 px-4 py-3 text-xs font-semibold text-stone-500 dark:border-white/10 dark:bg-white/5">
              {tx("restoreDelay")}
              <input
                type="number"
                min={50}
                max={2000}
                aria-label={tx("restoreDelay")}
                className="mt-1 w-32 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                value={settings.clipboard_restore_ms}
                onChange={(event) =>
                  setSettings((current) => ({
                    ...current,
                    clipboard_restore_ms: Number(event.target.value) || 0,
                  }))
                }
                onBlur={(event) =>
                  void persist({
                    clipboard_restore_ms: Number(event.target.value) || 300,
                  }).catch(() => undefined)
                }
              />
            </label>

            <div className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 dark:border-white/10 dark:bg-white/5">
              <h2 className="text-sm font-semibold">{tx("koraTitle")}</h2>
              <div className="mt-3">
                <Switch
                  checked={settings.kora_glossary_enabled}
                  label={tx("koraOn")}
                  onChange={(kora_glossary_enabled) => void persist({ kora_glossary_enabled })}
                />
              </div>
              <label className="mt-3 block text-xs font-semibold text-stone-500">
                {tx("koraUrl")}
                <input
                  className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                  value={settings.kora_server_url}
                  onChange={(event) =>
                    setSettings((current) => ({ ...current, kora_server_url: event.target.value }))
                  }
                  onBlur={(event) =>
                    void persist({ kora_server_url: event.target.value }).catch(() => undefined)
                  }
                />
              </label>
              <button
                type="button"
                className="mt-3 rounded-full bg-stone-900 px-4 py-2 text-sm font-semibold text-white dark:bg-white dark:text-stone-900"
                onClick={async () => {
                  try {
                    await persist({ kora_server_url: settings.kora_server_url });
                    const terms = await checkKoraGlossary();
                    if (!terms.trim()) {
                      setGlossary("");
                      setBanner({ kind: "info", text: tx("glossaryEmpty") });
                    } else {
                      setGlossary(terms);
                      setBanner(null);
                    }
                  } catch (error) {
                    setGlossary("");
                    setBanner({
                      kind: "error",
                      text: invokeErrorMessage(error, tx("koraOffline")),
                    });
                  }
                }}
              >
                {tx("testGlossary")}
              </button>
              {glossary ? (
                <p className="mt-3 rounded-2xl bg-stone-50 px-3 py-2 text-sm dark:bg-black/30">
                  {tx("glossaryPreview")}: {glossary}
                </p>
              ) : null}
            </div>

            <div className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 dark:border-white/10 dark:bg-white/5">
              <h2 className="text-sm font-semibold">{tx("noiseTitle")}</h2>
              <label className="mt-3 block text-xs font-semibold text-stone-500">
                {tx("denoise")}
                <select
                  className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                  value={settings.denoise}
                  onChange={(event) => void persist({ denoise: event.target.value })}
                >
                  <option value="spectral">{tx("spectral")}</option>
                  <option value="none">{tx("denoiseNone")}</option>
                </select>
              </label>
              <label className="mt-3 block text-xs font-semibold text-stone-500">
                {tx("speakerProfile")}
                <input
                  placeholder={tx("ownerPlaceholder")}
                  className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                  value={settings.speaker_profile}
                  onChange={(event) =>
                    setSettings((current) => ({ ...current, speaker_profile: event.target.value }))
                  }
                  onBlur={() => void persist({ speaker_profile: settings.speaker_profile })}
                />
              </label>
              <label className="mt-3 block text-xs font-semibold text-stone-500">
                {tx("customPrompt")}
                <textarea
                  rows={3}
                  className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                  value={settings.custom_prompt}
                  onChange={(event) =>
                    setSettings((current) => ({ ...current, custom_prompt: event.target.value }))
                  }
                  onBlur={() => void persist({ custom_prompt: settings.custom_prompt })}
                />
              </label>
            </div>
          </section>
        ) : null}

        {tab === "engine" ? (
          <section role="tabpanel" className="flex flex-col gap-4">
            <div className="flex gap-1 rounded-full bg-stone-200/70 p-1 dark:bg-white/10">
              <button
                type="button"
                className={`flex-1 rounded-full px-3 py-2 text-sm font-semibold ${
                  settings.asr_mode === "managed"
                    ? "bg-white shadow-sm dark:bg-stone-900"
                    : "text-stone-500"
                }`}
                onClick={() => void persist({ asr_mode: "managed" })}
              >
                {tx("managedLocal")}
              </button>
              <button
                type="button"
                className={`flex-1 rounded-full px-3 py-2 text-sm font-semibold ${
                  settings.asr_mode === "external"
                    ? "bg-white shadow-sm dark:bg-stone-900"
                    : "text-stone-500"
                }`}
                onClick={() => void persist({ asr_mode: "external" })}
              >
                {tx("externalUrl")}
              </button>
            </div>

            {settings.asr_mode !== "external" ? (
              <>
                <Switch
                  checked={settings.auto_start_engine}
                  label={tx("autoStartEngine")}
                  onChange={(auto_start_engine) => void persist({ auto_start_engine })}
                />
                <ul aria-label={tx("discoveredModels")} className="grid gap-2">
                  {discover.models.map((model) => (
                    <li key={model.path}>
                      <button
                        type="button"
                        className={`flex w-full items-center justify-between rounded-2xl border px-4 py-3 text-left ${
                          settings.model_path === model.path
                            ? "border-indigo-400 bg-indigo-50 dark:bg-indigo-400/10"
                            : "border-stone-200 bg-white dark:border-white/10 dark:bg-white/5"
                        }`}
                        onClick={() => void persist({ model_path: model.path })}
                      >
                        <span>
                          <span className="block font-semibold">{model.name}</span>
                          <span className="block text-xs text-stone-500">{tx("mbUnknown")}</span>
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

                <div className="grid gap-3 md:grid-cols-2">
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
                        onClick={async () => {
                          const folder = await pickFolder();
                          if (folder) {
                            await persist({ model_path: folder });
                          }
                        }}
                      >
                        {tx("browseModel")}
                      </button>
                    </div>
                  </label>
                  <label className="text-xs font-semibold text-stone-500">
                    {tx("repoPath")}
                    <div className="mt-1 flex gap-2">
                      <input
                        value={settings.repo_path}
                        onChange={(event) =>
                          setSettings((current) => ({ ...current, repo_path: event.target.value }))
                        }
                        onBlur={() => void persist({ repo_path: settings.repo_path })}
                        className="flex-1 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                      />
                      <button
                        type="button"
                        className="rounded-2xl border border-stone-200 px-3 text-sm font-semibold dark:border-white/10"
                        onClick={async () => {
                          const folder = await pickFolder();
                          if (folder) {
                            await persist({ repo_path: folder });
                          }
                        }}
                      >
                        {tx("browseRepo")}
                      </button>
                    </div>
                  </label>
                </div>

                <label className="text-xs font-semibold text-stone-500">
                  {tx("port")}
                  <input
                    type="number"
                    aria-label={tx("port")}
                    value={settings.port}
                    onChange={(event) =>
                      setSettings((current) => ({
                        ...current,
                        port: Number(event.target.value) || 0,
                      }))
                    }
                    onBlur={() => void persist({ port: settings.port })}
                    className="mt-1 w-32 rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
                  />
                </label>
              </>
            ) : (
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
                      await persist({ asr_mode: "external", asr_server_url: externalUrl });
                      setHealth(await checkAsrHealth());
                    }}
                  >
                    {tx("saveAndHealth")}
                  </button>
                </div>
              </label>
            )}

            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className="rounded-full bg-indigo-600 px-5 py-2.5 text-sm font-semibold text-white"
                onClick={async () => {
                  try {
                    const status = await startVoiceEngine();
                    setEngine(status);
                    setLogsOpen(true);
                    setBanner(null);
                  } catch (error) {
                    setBanner({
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
                    setEngine(await stopVoiceEngine());
                    setBanner(null);
                  } catch (error) {
                    setBanner({
                      kind: "error",
                      text: invokeErrorMessage(error, tx("actionFailed")),
                    });
                  }
                }}
              >
                {tx("stopEngine")}
              </button>
              <button
                type="button"
                className="rounded-full border border-stone-200 px-5 py-2.5 text-sm font-semibold dark:border-white/10"
                onClick={async () => {
                  setHealth(await checkAsrHealth());
                }}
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
          </section>
        ) : null}
      </div>
    </div>
  );
}
