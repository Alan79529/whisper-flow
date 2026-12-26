import { useEffect, useState } from "react";
import { checkKoraGlossary } from "../api/tauri";
import { t, type Locale, type MessageKey } from "../i18n";
import { invokeErrorMessage } from "../lib/format";
import { HOTKEY_PRESETS, type AppSettings, type Banner } from "../types";
import { Switch } from "./Switch";

export function DictationSettingsPanel({
  settings,
  locale,
  onPersist,
  onDraft,
  onBanner,
}: {
  settings: AppSettings;
  locale: Locale;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
  onDraft: (partial: Partial<AppSettings>) => void;
  onBanner: (banner: Banner | null) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const [hotkeyDraft, setHotkeyDraft] = useState(settings.hotkey);
  const [glossary, setGlossary] = useState("");

  useEffect(() => {
    setHotkeyDraft(settings.hotkey);
  }, [settings.hotkey]);

  return (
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
              void onPersist({ hotkey: hotkeyDraft }).catch(() => undefined);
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
          onClick={() => void onPersist({ trigger_mode: "toggle" })}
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
          onClick={() => void onPersist({ trigger_mode: "push_to_talk" })}
        >
          <p className="font-semibold">{tx("pttModeTitle")}</p>
          <p className="mt-1 text-sm text-stone-500">{tx("pttModeHint")}</p>
        </button>
      </div>

      <Switch
        checked={settings.auto_paste}
        label={tx("autoPaste")}
        onChange={(auto_paste) => void onPersist({ auto_paste })}
      />
      <Switch
        checked={settings.restore_clipboard}
        label={tx("restoreClipboard")}
        onChange={(restore_clipboard) => void onPersist({ restore_clipboard })}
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
            onDraft({ clipboard_restore_ms: Number(event.target.value) || 0 })
          }
          onBlur={(event) =>
            void onPersist({
              clipboard_restore_ms: Number(event.target.value) || 300,
            }).catch(() => undefined)
          }
        />
      </label>

      <div className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 dark:border-white/10 dark:bg-white/5">
        <h2 className="text-sm font-semibold">{tx("boostersTitle")}</h2>
        <label className="mt-3 block text-xs font-semibold text-stone-500">
          {tx("languageLabel")}
          <select
            aria-label={tx("languageLabel")}
            className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
            value={settings.language}
            onChange={(event) => void onPersist({ language: event.target.value })}
          >
            <option value="zh">{tx("langZhMix")}</option>
            <option value="en">{tx("langEnOnly")}</option>
            <option value="auto">{tx("langAuto")}</option>
          </select>
        </label>
        <div className="mt-3 flex flex-col gap-3">
          <Switch
            checked={settings.glossary_postprocess}
            label={tx("glossaryPostprocess")}
            onChange={(glossary_postprocess) => void onPersist({ glossary_postprocess })}
          />
          <Switch
            checked={settings.app_aware_context}
            label={tx("appAwareContext")}
            onChange={(app_aware_context) => void onPersist({ app_aware_context })}
          />
          <p className="text-xs font-semibold text-stone-500">{tx("koraTitle")}</p>
          <Switch
            checked={settings.kora_glossary_enabled}
            label={tx("koraOn")}
            onChange={(kora_glossary_enabled) => void onPersist({ kora_glossary_enabled })}
          />
        </div>
        <label className="mt-3 block text-xs font-semibold text-stone-500">
          {tx("koraUrl")}
          <input
            className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
            value={settings.kora_server_url}
            onChange={(event) => onDraft({ kora_server_url: event.target.value })}
            onBlur={(event) =>
              void onPersist({ kora_server_url: event.target.value }).catch(() => undefined)
            }
          />
        </label>
        <button
          type="button"
          className="mt-3 rounded-full bg-stone-900 px-4 py-2 text-sm font-semibold text-white dark:bg-white dark:text-stone-900"
          onClick={async () => {
            try {
              await onPersist({ kora_server_url: settings.kora_server_url });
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
        {glossary ? (
          <p className="mt-3 rounded-2xl bg-stone-50 px-3 py-2 text-sm dark:bg-black/30">
            {tx("glossaryPreview")}: {glossary}
          </p>
        ) : null}
        <div className="mt-3 flex flex-col gap-3">
          <Switch
            checked={settings.feedback_hotwords_enabled}
            label={tx("feedbackHotwords")}
            onChange={(feedback_hotwords_enabled) =>
              void onPersist({ feedback_hotwords_enabled })
            }
          />
          <Switch
            checked={settings.retain_feedback_audio}
            label={tx("retainFeedbackAudio")}
            onChange={(retain_feedback_audio) => void onPersist({ retain_feedback_audio })}
          />
        </div>
      </div>

      <div className="rounded-3xl border border-stone-200/80 bg-white/90 p-4 dark:border-white/10 dark:bg-white/5">
        <h2 className="text-sm font-semibold">{tx("noiseTitle")}</h2>
        <label className="mt-3 block text-xs font-semibold text-stone-500">
          {tx("denoise")}
          <select
            className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
            value={settings.denoise}
            onChange={(event) => void onPersist({ denoise: event.target.value })}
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
            onChange={(event) => onDraft({ speaker_profile: event.target.value })}
            onBlur={() => void onPersist({ speaker_profile: settings.speaker_profile })}
          />
        </label>
        <label className="mt-3 block text-xs font-semibold text-stone-500">
          {tx("customPrompt")}
          <textarea
            rows={3}
            className="mt-1 w-full rounded-2xl border border-stone-200 px-3 py-2 text-sm dark:border-white/10 dark:bg-black/30"
            value={settings.custom_prompt}
            onChange={(event) => onDraft({ custom_prompt: event.target.value })}
            onBlur={() => void onPersist({ custom_prompt: settings.custom_prompt })}
          />
        </label>
      </div>
    </section>
  );
}
