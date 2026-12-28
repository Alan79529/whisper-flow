import {
  Check,
  ChevronDown,
  ClipboardPaste,
  Copy,
  Pencil,
  Search,
  Trash2,
} from "lucide-react";
import { useMemo, useState } from "react";
import {
  clearHistory,
  copyToClipboard,
  deleteHistoryItem,
  repasteHistoryText,
  sendHistoryFeedback,
} from "../../api/tauri";
import { t, type Locale, type MessageKey } from "../../i18n";
import {
  correctionDraft,
  formatDuration,
  formatLatency,
  formatTimestamp,
  invokeErrorMessage,
} from "../../lib/format";
import type { Banner, HistoryItem } from "../../types";

function shortModelTag(model: string): string | null {
  const lower = model.toLowerCase();
  if (!lower) return null;
  if (lower.includes("v6") || lower.includes("large-v3-pro")) return "v6";
  if (lower.includes("v5") || lower.includes("turbo")) return "v5";
  return null;
}

export function IslandHistoryPanel({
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
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) {
      return history;
    }
    return history.filter((item) =>
      [item.text, item.edited_text, item.model].join(" ").toLowerCase().includes(q),
    );
  }, [history, query]);

  const handleCopy = async (item: HistoryItem) => {
    const text = item.edited_text || item.text;
    await copyToClipboard(text);
    setCopiedId(item.id);
    window.setTimeout(() => {
      setCopiedId((current) => (current === item.id ? null : current));
    }, 1200);
  };

  const handleRepaste = async (item: HistoryItem) => {
    const text = item.edited_text || item.text;
    try {
      await repasteHistoryText(text);
      onBanner(null);
    } catch (error) {
      onBanner({
        kind: "error",
        text: invokeErrorMessage(error, tx("repasteFailed")),
      });
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-1.5">
        <div className="relative flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-white/35" />
          <input
            aria-label={tx("searchHistory")}
            placeholder={tx("searchHistory")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            className="wf-field w-full rounded-xl py-1.5 pl-8 pr-2.5 text-[12px]"
          />
        </div>
        <button
          type="button"
          disabled={history.length === 0}
          className="shrink-0 rounded-xl bg-white/[0.06] px-2.5 py-1.5 text-[11px] font-medium text-white/70 transition hover:bg-white/12 hover:text-white disabled:opacity-35"
          onClick={() => {
            void clearHistory().then(() => {
              onHistory([]);
              setExpandedId(null);
              setEditingId(null);
            });
          }}
        >
          {tx("clearHistory")}
        </button>
      </div>

      {filtered.length === 0 ? (
        <div className="wf-card flex flex-col items-center justify-center rounded-2xl px-4 py-10 text-center">
          <p className="text-[12px] font-medium text-white/65">{tx("noHistory")}</p>
          <p className="mt-1 text-[11px] text-white/38">{tx("historyEmptyHint")}</p>
        </div>
      ) : (
        <ul className="flex flex-col gap-1.5" data-testid="island-history-list">
          {filtered.map((item) => {
            const expanded = expandedId === item.id;
            const editing = editingId === item.id;
            const tag = shortModelTag(item.model);
            const displayText = item.edited_text || item.text;
            return (
              <li key={item.id} className="wf-card rounded-2xl transition hover:border-white/14">
                <div className="flex items-center gap-2 px-3 py-2">
                  <button
                    type="button"
                    aria-expanded={expanded}
                    className="min-w-0 flex-1 text-left"
                    onClick={() => {
                      setExpandedId(expanded ? null : item.id);
                      if (expanded) {
                        setEditingId(null);
                      }
                    }}
                  >
                    <p
                      className={`text-[12.5px] leading-snug text-white/92 ${
                        expanded ? "whitespace-pre-wrap break-words" : "truncate"
                      }`}
                    >
                      {displayText}
                    </p>
                    <div className="mt-1 flex items-center gap-1.5 text-[10px] text-white/42">
                      <span>{formatTimestamp(item.created_at, locale)}</span>
                      {tag ? (
                        <span className="rounded bg-white/8 px-1 py-px font-mono text-[9.5px] text-white/65">
                          {tag}
                        </span>
                      ) : null}
                      {item.pasted ? (
                        <span className="text-emerald-300/80">{tx("pasted")}</span>
                      ) : null}
                      {item.feedback_sent ? (
                        <span className="text-indigo-300/90">{tx("m4Sent")}</span>
                      ) : null}
                    </div>
                  </button>

                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      aria-label={tx("repaste")}
                      title={tx("repaste")}
                      className="flex size-7 items-center justify-center rounded-lg bg-white/[0.06] text-white/70 transition hover:bg-indigo-500/25 hover:text-indigo-200"
                      onClick={() => void handleRepaste(item)}
                    >
                      <ClipboardPaste className="size-3.5" />
                    </button>
                    <button
                      type="button"
                      aria-label={tx("copy")}
                      title={tx("copy")}
                      className="flex size-7 items-center justify-center rounded-lg bg-white/[0.06] text-white/70 transition hover:bg-white/14 hover:text-white"
                      onClick={() => void handleCopy(item)}
                    >
                      {copiedId === item.id ? (
                        <Check className="size-3.5 text-emerald-400" />
                      ) : (
                        <Copy className="size-3.5" />
                      )}
                    </button>
                    <button
                      type="button"
                      aria-label={expanded ? tx("islandCollapse") : tx("islandExpand")}
                      className="flex size-6 items-center justify-center rounded-lg text-white/40 transition hover:text-white/80"
                      onClick={() => setExpandedId(expanded ? null : item.id)}
                    >
                      <ChevronDown
                        className={`size-3.5 transition-transform duration-150 ${
                          expanded ? "rotate-180" : ""
                        }`}
                      />
                    </button>
                  </div>
                </div>

                {expanded ? (
                  <div className="border-t border-white/[0.07] px-3 py-2">
                    <div className="flex items-center justify-between text-[10.5px] text-white/45">
                      <span className="font-mono tabular-nums">
                        {formatDuration(item.duration_ms)} · {formatLatency(item.latency_ms)}
                      </span>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          className="inline-flex items-center gap-1 text-indigo-300 hover:text-indigo-200"
                          onClick={() => setEditingId(editing ? null : item.id)}
                        >
                          <Pencil className="size-3" />
                          {tx("correctToggle")}
                        </button>
                        <button
                          type="button"
                          aria-label={tx("delete")}
                          className="inline-flex items-center gap-1 text-rose-300/80 hover:text-rose-200"
                          onClick={() => {
                            void deleteHistoryItem(item.id).then(() => {
                              onHistory(history.filter((row) => row.id !== item.id));
                              if (expandedId === item.id) setExpandedId(null);
                            });
                          }}
                        >
                          <Trash2 className="size-3" />
                          {tx("delete")}
                        </button>
                      </div>
                    </div>

                    {editing ? (
                      <div className="mt-2 flex flex-col gap-1.5">
                        <textarea
                          aria-label={tx("correctEditor")}
                          rows={2}
                          value={correctionDraft(item, drafts[item.id])}
                          onChange={(event) =>
                            setDrafts((current) => ({
                              ...current,
                              [item.id]: event.target.value,
                            }))
                          }
                          className="wf-field w-full rounded-xl px-2.5 py-1.5 text-[12px]"
                        />
                        <div className="flex justify-end">
                          <button
                            type="button"
                            className="inline-flex items-center gap-1 rounded-full bg-indigo-500 px-3 py-1 text-[11px] font-semibold text-white hover:bg-indigo-400"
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
                                setEditingId(null);
                                onBanner(null);
                              } catch (error) {
                                onBanner({
                                  kind: "error",
                                  text: invokeErrorMessage(error, tx("m4Failed")),
                                });
                              }
                            }}
                          >
                            <Check className="size-3" />
                            {tx("sendM4")}
                          </button>
                        </div>
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
