import { ChevronRight, Copy, FolderOpen, Link2, Stethoscope } from "lucide-react";
import { useEffect, useState } from "react";
import {
  checkAsrHealth,
  checkKoraGlossary,
  copyToClipboard,
  getSettings,
  pickFolder,
  runDoctor,
  snapIslandDock,
  switchVoiceModel,
  syncKoraAsrEndpoint,
} from "../../api/tauri";
import { normalizeLocale, t, type Locale, type MessageKey } from "../../i18n";
import { invokeErrorMessage } from "../../lib/format";
import {
  HOTKEY_PRESETS,
  type AppSettings,
  type Banner,
  type DoctorReport,
  type EngineStatus,
  type HealthStatus,
} from "../../types";

function formatDoctorClipboardReport(report: DoctorReport): string {
  const reportLocale = normalizeLocale(report.locale);
  const isEn = reportLocale === "en";
  const header = isEn
    ? `WhisperFlow Doctor v${report.version} (${report.generated_at})\nSummary: ${report.pass_count} pass, ${report.warn_count} warn, ${report.fail_count} fail`
    : `WhisperFlow 本地自检报告 v${report.version} (${report.generated_at})\n汇总：${report.pass_count} 项通过，${report.warn_count} 项提醒，${report.fail_count} 项异常`;
  const lines = report.checks.map((check) => {
    const tag = check.status.toUpperCase();
    const base = `[${tag}] ${check.title}: ${check.summary}`;
    return check.hint ? `${base}\n  ${isEn ? "Hint: " : "建议："}${check.hint}` : base;
  });
  return [header, ...lines].join("\n");
}

function ToggleRow({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-3 py-1.5">
      <span className="text-[12px] text-white/82">{label}</span>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${
          checked ? "bg-emerald-500" : "bg-white/15"
        }`}
        onClick={() => onChange(!checked)}
      >
        <span
          className={`absolute top-0.5 size-4 rounded-full bg-white shadow-sm transition-[left] duration-150 ${
            checked ? "left-[18px]" : "left-0.5"
          }`}
        />
      </button>
    </div>
  );
}

export function IslandSettingsPanel({
  settings,
  engine,
  dock,
  locale,
  onPersist,
  onDraft,
  onSettings,
  onHealth,
  onDock,
  onBanner,
  onRefreshHub,
}: {
  settings: AppSettings;
  engine: EngineStatus;
  dock: string;
  locale: Locale;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
  onDraft: (partial: Partial<AppSettings>) => void;
  onSettings: (settings: AppSettings) => void;
  onHealth: (health: HealthStatus) => void;
  onDock: (dock: "top" | "bottom") => void;
  onBanner: (banner: Banner | null) => void;
  onRefreshHub: () => Promise<void>;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const [hotkeyDraft, setHotkeyDraft] = useState(settings.hotkey);
  const [externalUrl, setExternalUrl] = useState(settings.asr_server_url);
  const [glossary, setGlossary] = useState("");
  const [doctorReport, setDoctorReport] = useState<DoctorReport | null>(null);
  const [doctorRunning, setDoctorRunning] = useState(false);
  const [doctorCopied, setDoctorCopied] = useState(false);

  useEffect(() => {
    setHotkeyDraft(settings.hotkey);
  }, [settings.hotkey]);

  useEffect(() => {
    setExternalUrl(settings.asr_server_url);
  }, [settings.asr_server_url]);

  const activeDock = dock === "bottom" ? "bottom" : "top";

  return (
    <div className="flex flex-col gap-2.5">
      {/* 1. Shortcut & Trigger */}
      <section className="wf-card rounded-2xl p-3">
        <h3 className="text-[11px] font-semibold uppercase tracking-wider text-white/45">
          {tx("settingsHotkeySection")}
        </h3>
        <div className="mt-2 flex flex-wrap gap-1.5">
          {HOTKEY_PRESETS.map((preset) => (
            <button
              key={preset}
              type="button"
              className={`rounded-full px-2.5 py-1 font-mono text-[11px] font-medium transition ${
                hotkeyDraft === preset
                  ? "bg-white text-slate-950"
                  : "bg-white/[0.07] text-white/75 hover:bg-white/14"
              }`}
              onClick={() => {
                setHotkeyDraft(preset);
                void onPersist({ hotkey: preset });
              }}
            >
              {preset}
            </button>
          ))}
        </div>
        <div className="mt-2 flex items-center gap-1.5">
          <input
            aria-label={tx("customHotkey")}
            value={hotkeyDraft}
            onChange={(event) => setHotkeyDraft(event.target.value)}
            className="wf-field min-w-0 flex-1 rounded-lg px-2.5 py-1.5 font-mono text-[11.5px]"
          />
          <button
            type="button"
            className="shrink-0 rounded-lg bg-indigo-500 px-3 py-1.5 text-[11px] font-semibold text-white hover:bg-indigo-400"
            onClick={() => void onPersist({ hotkey: hotkeyDraft })}
          >
            {tx("saveHotkey")}
          </button>
        </div>

        <div className="mt-2.5 grid grid-cols-2 gap-1 rounded-xl bg-black/30 p-0.5">
          {(
            [
              ["toggle", tx("toggleBadge")],
              ["push_to_talk", tx("pttBadge")],
            ] as const
          ).map(([mode, label]) => (
            <button
              key={mode}
              type="button"
              className={`rounded-lg py-1 text-[11px] font-medium transition ${
                settings.trigger_mode === mode
                  ? "bg-white/15 text-white shadow-sm"
                  : "text-white/50 hover:text-white/80"
              }`}
              onClick={() => void onPersist({ trigger_mode: mode })}
            >
              {label}
            </button>
          ))}
        </div>
      </section>

      {/* 2. Island Dock & Paste / Startup */}
      <section className="wf-card rounded-2xl p-3">
        <h3 className="text-[11px] font-semibold uppercase tracking-wider text-white/45">
          {tx("settingsIslandSection")}
        </h3>

        <div className="mt-2 flex items-center justify-between gap-2">
          <span className="text-[12px] text-white/82">{tx("islandDockTitle")}</span>
          <div className="flex rounded-xl bg-black/30 p-0.5">
            {(
              [
                ["top", tx("islandDockTop")],
                ["bottom", tx("islandDockBottom")],
              ] as const
            ).map(([pos, label]) => (
              <button
                key={pos}
                type="button"
                aria-pressed={activeDock === pos}
                className={`rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                  activeDock === pos
                    ? "bg-white/15 text-white shadow-sm"
                    : "text-white/50 hover:text-white/80"
                }`}
                onClick={() => {
                  onDock(pos);
                  void snapIslandDock(pos)
                    .then((layout) => {
                      const next = layout.dock === "bottom" ? "bottom" : "top";
                      onDock(next);
                      onDraft({ island_dock: next });
                    })
                    .catch((error) => {
                      onBanner({
                        kind: "error",
                        text: invokeErrorMessage(error, tx("actionFailed")),
                      });
                    });
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="mt-1.5 divide-y divide-white/[0.06]">
          <ToggleRow
            label={tx("autoPaste")}
            checked={settings.auto_paste}
            onChange={(auto_paste) => void onPersist({ auto_paste })}
          />
          <ToggleRow
            label={tx("restoreClipboard")}
            checked={settings.restore_clipboard}
            onChange={(restore_clipboard) => void onPersist({ restore_clipboard })}
          />
          <ToggleRow
            label={tx("autoStartEngine")}
            checked={settings.auto_start_engine}
            onChange={(auto_start_engine) => void onPersist({ auto_start_engine })}
          />
        </div>
        <p className="mt-2 text-[10.5px] leading-relaxed text-white/42">{tx("islandTrayHint")}</p>
      </section>

      {/* 3. Folded Accuracy & Kora Glossary */}
      <details className="wf-card group rounded-2xl">
        <summary className="flex cursor-pointer list-none items-center justify-between px-3 py-2.5 text-[12px] font-medium text-white/85">
          <span>{tx("settingsAccuracySection")}</span>
          <ChevronRight className="size-3.5 text-white/45 transition-transform group-open:rotate-90" />
        </summary>
        <div className="border-t border-white/[0.07] px-3 pb-3 pt-2">
          <label className="block text-[11px] text-white/55">
            {tx("languageLabel")}
            <select
              aria-label={tx("languageLabel")}
              value={settings.language}
              onChange={(event) => void onPersist({ language: event.target.value })}
              className="wf-field mt-1 w-full rounded-lg px-2.5 py-1.5 text-[12px]"
            >
              <option value="zh">{tx("langZhMix")}</option>
              <option value="en">{tx("langEnOnly")}</option>
              <option value="auto">{tx("langAuto")}</option>
            </select>
          </label>

          <div className="mt-2 divide-y divide-white/[0.06]">
            <ToggleRow
              label={tx("glossaryPostprocess")}
              checked={settings.glossary_postprocess}
              onChange={(glossary_postprocess) => void onPersist({ glossary_postprocess })}
            />
            <ToggleRow
              label={tx("appAwareContext")}
              checked={settings.app_aware_context}
              onChange={(app_aware_context) => void onPersist({ app_aware_context })}
            />
            <ToggleRow
              label={tx("koraOn")}
              checked={settings.kora_glossary_enabled}
              onChange={(kora_glossary_enabled) => void onPersist({ kora_glossary_enabled })}
            />
            <ToggleRow
              label={tx("feedbackHotwords")}
              checked={settings.feedback_hotwords_enabled}
              onChange={(feedback_hotwords_enabled) =>
                void onPersist({ feedback_hotwords_enabled })
              }
            />
            <ToggleRow
              label={tx("retainFeedbackAudio")}
              checked={settings.retain_feedback_audio}
              onChange={(retain_feedback_audio) => void onPersist({ retain_feedback_audio })}
            />
          </div>

          <div className="mt-2 flex flex-wrap gap-1.5">
            <button
              type="button"
              className="rounded-lg bg-white/10 px-2.5 py-1 text-[11px] font-medium text-white/85 hover:bg-white/16"
              onClick={async () => {
                try {
                  const terms = await checkKoraGlossary();
                  if (!terms.trim()) {
                    setGlossary("");
                    onBanner({ kind: "info", text: tx("glossaryEmpty") });
                  } else {
                    setGlossary(terms);
                    onBanner(null);
                  }
                } catch (error) {
                  setGlossary("");
                  onBanner({
                    kind: "error",
                    text: invokeErrorMessage(error, tx("koraOffline")),
                  });
                }
              }}
            >
              {tx("testGlossary")}
            </button>
            <button
              type="button"
              className="inline-flex items-center gap-1 rounded-lg bg-indigo-500/25 px-2.5 py-1 text-[11px] font-medium text-indigo-200 hover:bg-indigo-500/35"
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
              <Link2 className="size-3" />
              {tx("syncKora")}
            </button>
          </div>
          {glossary ? (
            <p className="mt-2 rounded-lg bg-black/30 px-2.5 py-1.5 text-[11px] text-white/65">
              {glossary}
            </p>
          ) : null}

          <label className="mt-2.5 block text-[11px] text-white/55">
            {tx("customPrompt")}
            <textarea
              rows={2}
              value={settings.custom_prompt}
              onChange={(event) => onDraft({ custom_prompt: event.target.value })}
              onBlur={() => void onPersist({ custom_prompt: settings.custom_prompt })}
              className="wf-field mt-1 w-full rounded-lg px-2.5 py-1.5 text-[11.5px]"
            />
          </label>
        </div>
      </details>

      {/* 4. Folded Models, Mirror & Engine Directory */}
      <details className="wf-card group rounded-2xl">
        <summary className="flex cursor-pointer list-none items-center justify-between px-3 py-2.5 text-[12px] font-medium text-white/85">
          <span>{tx("settingsAdvancedSection")}</span>
          <ChevronRight className="size-3.5 text-white/45 transition-transform group-open:rotate-90" />
        </summary>
        <div className="flex flex-col gap-2.5 border-t border-white/[0.07] px-3 pb-3 pt-2.5">
          <label className="block text-[11px] text-white/55">
            {tx("mirrorLabel")}
            <select
              aria-label={tx("mirrorLabel")}
              value={settings.preferred_mirror}
              onChange={(event) => void onPersist({ preferred_mirror: event.target.value })}
              className="wf-field mt-1 w-full rounded-lg px-2.5 py-1.5 text-[12px]"
            >
              <option value="auto">{tx("mirrorAuto")}</option>
              <option value="hf-mirror">{tx("mirrorHf")}</option>
              <option value="huggingface">{tx("mirrorOfficial")}</option>
            </select>
          </label>

          <label className="block text-[11px] text-white/55">
            {tx("modelFolder")}
            <div className="mt-1 flex gap-1.5">
              <input
                readOnly
                value={settings.model_path}
                className="wf-field min-w-0 flex-1 rounded-lg px-2.5 py-1.5 font-mono text-[10.5px] text-white/70"
              />
              <button
                type="button"
                aria-label={tx("browseModel")}
                className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-white/10 px-2.5 text-[11px] font-medium text-white/85 hover:bg-white/16"
                onClick={async () => {
                  const folder = await pickFolder();
                  if (!folder) return;
                  try {
                    onHealth(await switchVoiceModel(folder));
                    onSettings(await getSettings());
                    await onRefreshHub();
                    onBanner(null);
                  } catch (error) {
                    onBanner({
                      kind: "error",
                      text: invokeErrorMessage(error, tx("switchFailed")),
                    });
                  }
                }}
              >
                <FolderOpen className="size-3" />
                {tx("browseRepo")}
              </button>
            </div>
          </label>

          <div className="grid grid-cols-[1fr_76px] gap-1.5">
            <label className="block text-[11px] text-white/55">
              {tx("repoPath")}
              <input
                value={settings.repo_path}
                onChange={(event) => onDraft({ repo_path: event.target.value })}
                onBlur={() => void onPersist({ repo_path: settings.repo_path })}
                className="wf-field mt-1 w-full rounded-lg px-2.5 py-1.5 font-mono text-[10.5px]"
              />
            </label>
            <label className="block text-[11px] text-white/55">
              {tx("port")}
              <input
                type="number"
                aria-label={tx("port")}
                value={settings.port}
                onChange={(event) => onDraft({ port: Number(event.target.value) || 0 })}
                onBlur={() => void onPersist({ port: settings.port })}
                className="wf-field mt-1 w-full rounded-lg px-2 py-1.5 font-mono text-[11px]"
              />
            </label>
          </div>

          <label className="block text-[11px] text-white/55">
            {tx("asrUrl")}
            <div className="mt-1 flex gap-1.5">
              <input
                value={externalUrl}
                onChange={(event) => setExternalUrl(event.target.value)}
                className="wf-field min-w-0 flex-1 rounded-lg px-2.5 py-1.5 font-mono text-[10.5px]"
              />
              <button
                type="button"
                className="shrink-0 rounded-lg bg-white/10 px-2.5 py-1 text-[11px] font-medium text-white/85 hover:bg-white/16"
                onClick={async () => {
                  const nextMode =
                    externalUrl.trim() === `http://127.0.0.1:${settings.port}`
                      ? "managed"
                      : "external";
                  await onPersist({ asr_mode: nextMode, asr_server_url: externalUrl });
                  onHealth(await checkAsrHealth());
                }}
              >
                {tx("saveAndHealth")}
              </button>
            </div>
          </label>

          <details className="rounded-xl bg-black/35 p-2.5 ring-1 ring-white/[0.07]">
            <summary className="cursor-pointer text-[11px] font-medium text-white/65">
              {tx("engineLogs")}
            </summary>
            <pre className="wf-scroll mt-2 max-h-28 overflow-auto font-mono text-[10px] leading-relaxed text-white/60">
              {engine.logs.length > 0 ? engine.logs.join("\n") : tx("logsEmpty")}
            </pre>
          </details>
        </div>
      </details>

      {/* 5. Folded Local Diagnostics */}
      <details className="wf-card group rounded-2xl">
        <summary className="flex cursor-pointer list-none items-center justify-between px-3 py-2.5 text-[12px] font-medium text-white/85">
          <span className="inline-flex items-center gap-1.5">
            <Stethoscope className="size-3.5 text-white/55" />
            {tx("settingsDiagnosticsSection")}
          </span>
          <ChevronRight className="size-3.5 text-white/45 transition-transform group-open:rotate-90" />
        </summary>
        <div className="flex flex-col gap-2 border-t border-white/[0.07] px-3 pb-3 pt-2.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              disabled={doctorRunning}
              className="rounded-lg bg-indigo-500 px-2.5 py-1 text-[11px] font-semibold text-white transition hover:bg-indigo-400 disabled:opacity-55"
              onClick={async () => {
                setDoctorRunning(true);
                setDoctorCopied(false);
                try {
                  const report = await runDoctor(false);
                  setDoctorReport(report);
                  onBanner(null);
                } catch {
                  setDoctorReport(null);
                  onBanner({
                    kind: "error",
                    text: tx("diagnosticsFailed"),
                  });
                } finally {
                  setDoctorRunning(false);
                }
              }}
            >
              {doctorRunning ? tx("runningDiagnostics") : tx("runDiagnostics")}
            </button>
            {doctorReport ? (
              <button
                type="button"
                disabled={doctorRunning}
                className="inline-flex items-center gap-1 rounded-lg bg-white/10 px-2.5 py-1 text-[11px] font-medium text-white/85 hover:bg-white/16 disabled:opacity-55"
                onClick={async () => {
                  try {
                    await copyToClipboard(formatDoctorClipboardReport(doctorReport));
                    setDoctorCopied(true);
                  } catch {
                    onBanner({
                      kind: "error",
                      text: tx("actionFailed"),
                    });
                  }
                }}
              >
                <Copy className="size-3" />
                {doctorCopied ? tx("copiedDiagnosticReport") : tx("copyDiagnosticReport")}
              </button>
            ) : null}
          </div>

          {doctorReport ? (
            <ul className="flex flex-col gap-1.5" data-testid="doctor-results-list">
              {doctorReport.checks.map((check) => {
                const badgeClass =
                  check.status === "pass"
                    ? "bg-emerald-500/20 text-emerald-300"
                    : check.status === "warn"
                      ? "bg-amber-500/20 text-amber-300"
                      : "bg-rose-500/20 text-rose-300";
                const statusLabel =
                  check.status === "pass"
                    ? tx("diagPass")
                    : check.status === "warn"
                      ? tx("diagWarn")
                      : tx("diagFail");
                return (
                  <li
                    key={check.id}
                    className="rounded-xl bg-black/30 px-2.5 py-2 ring-1 ring-white/[0.06]"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[11px] font-medium text-white/88">{check.title}</span>
                      <span
                        className={`shrink-0 rounded-full px-1.5 py-0.5 text-[10px] font-semibold ${badgeClass}`}
                      >
                        {statusLabel}
                      </span>
                    </div>
                    <p className="mt-0.5 text-[10.5px] leading-relaxed text-white/65">
                      {check.summary}
                    </p>
                    {check.hint ? (
                      <p className="mt-0.5 text-[10px] leading-relaxed text-amber-200/75">
                        {check.hint}
                      </p>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          ) : (
            <p className="text-[10.5px] leading-relaxed text-white/45">
              {tx("diagnosticsIdleHint")}
            </p>
          )}
        </div>
      </details>
    </div>
  );
}
