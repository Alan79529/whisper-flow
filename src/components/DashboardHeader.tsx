import { Moon, Sun } from "lucide-react";
import { t, type Locale, type MessageKey } from "../i18n";
import { APP_VERSION, type AppSettings } from "../types";

export function DashboardHeader({
  locale,
  isDark,
  onPersist,
}: {
  locale: Locale;
  isDark: boolean;
  onPersist: (partial: Partial<AppSettings>) => Promise<AppSettings>;
}) {
  const tx = (key: MessageKey) => t(locale, key);
  return (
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
            onClick={() => void onPersist({ locale: "zh-CN" })}
          >
            {tx("languageZh")}
          </button>
          <button
            type="button"
            aria-pressed={locale === "en"}
            className={`rounded-full px-3 py-1.5 ${locale === "en" ? "bg-stone-900 text-white dark:bg-white dark:text-stone-900" : "text-stone-500"}`}
            onClick={() => void onPersist({ locale: "en" })}
          >
            {tx("languageEn")}
          </button>
        </div>
        <button
          type="button"
          aria-label={isDark ? tx("themeLight") : tx("themeDark")}
          className="rounded-full border border-stone-200 bg-white/80 p-2 dark:border-white/10 dark:bg-white/5"
          onClick={() => void onPersist({ theme: isDark ? "light" : "dark" })}
        >
          {isDark ? <Sun className="size-4" /> : <Moon className="size-4" />}
        </button>
      </div>
    </header>
  );
}
