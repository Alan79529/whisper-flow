import { Check, Copy, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import {
  clearHistory,
  copyToClipboard,
  deleteHistoryItem,
  sendHistoryFeedback,
} from "../api/tauri";
import { t, type Locale, type MessageKey } from "../i18n";
import {
  correctionDraft,
  formatDuration,
  formatLatency,
  formatTimestamp,
  invokeErrorMessage,
} from "../lib/format";
import type { Banner, HistoryItem } from "../types";

export function HistoryPanel({
  history,
  locale,
  onHistory,
  onBanner,
}: {
  history: HistoryItem[];
  locale: Locale;
  onHistory: (items: HistoryItem[]) => void;
  onBanner: (banner: Banner | null) => void;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  const [query, setQuery] = useState("");
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) {
      return history;
    }
    return history.filter((item) =>
      [item.text, item.edited_text, item.model].join(" ").toLowerCase().includes(q),
    );
  }, [history, query]);

  return (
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
            void clearHistory().then(() => onHistory([]));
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
              {item.audio_file ? (
                <span className="rounded-full bg-amber-50 px-2 py-0.5 font-semibold text-amber-800 dark:bg-amber-400/15 dark:text-amber-200">
                  {tx("audioCached")}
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
                    onHistory(
                      history.map((row) =>
                        row.id === item.id
                          ? { ...row, edited_text: corrected, feedback_sent: true }
                          : row,
                      ),
                    );
                    onBanner(null);
                  } catch (error) {
                    onBanner({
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
                    onHistory(history.filter((row) => row.id !== item.id)),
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
  );
}
