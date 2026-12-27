import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight } from "lucide-react";

import { Num } from "@/components/Num";
import { IconButton } from "@/components/ui/Button";
import { currentLanguage } from "@/i18n";
import { useToday } from "@/lib/today";
import { shiftIso } from "@/lib/training";

/** Saturday, as in the calendar. */
const FIRST_DAY = 6;
const OLDEST = 100;
const AHEAD = 2;

const utc = (iso: string) => new Date(`${iso}T00:00:00Z`);
const isoOf = (year: number, month: number, day: number) =>
  new Date(Date.UTC(year, month, day)).toISOString().slice(0, 10);

/** One month, in the app's language, to click a day in. */
export default function MonthPicker({
  value,
  onPick,
}: {
  /** ISO YYYY-MM-DD, or anything else for "none yet". */
  value: string;
  onPick: (iso: string) => void;
}) {
  const { t } = useTranslation();
  const today = useToday();
  const locale = currentLanguage() === "ar" ? "ar-DZ" : "fr-DZ";

  const chosen = /^\d{4}-\d{2}-\d{2}$/.test(value) ? value : null;
  /** The day the arrows are on; its month is the one shown. */
  const [cursor, setCursor] = useState(chosen ?? today);
  const moved = useRef(false);
  const grid = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    grid.current?.querySelector<HTMLButtonElement>(`[data-day="${cursor}"]`)?.focus();
  }, [cursor]);

  const year = Number(cursor.slice(0, 4));
  const month = Number(cursor.slice(5, 7)) - 1;
  const lastDay = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
  const blanks = (new Date(Date.UTC(year, month, 1)).getUTCDay() - FIRST_DAY + 7) % 7;

  const show = (y: number, m: number) => {
    const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
    setCursor(isoOf(y, m, Math.min(Number(cursor.slice(8)), last)));
  };

  const monthName = new Intl.DateTimeFormat(locale, { month: "long", timeZone: "UTC" });
  const weekday = new Intl.DateTimeFormat(locale, { weekday: "narrow", timeZone: "UTC" });
  const fullDay = new Intl.DateTimeFormat(locale, { dateStyle: "full", timeZone: "UTC" });
  const thisYear = Number(today.slice(0, 4));
  const years = Array.from({ length: OLDEST + AHEAD + 1 }, (_, i) => thisYear + AHEAD - i);
  if (!years.includes(year)) years.push(year);

  function onKey(event: KeyboardEvent) {
    const forward = currentLanguage() === "ar" ? "ArrowLeft" : "ArrowRight";
    const back = currentLanguage() === "ar" ? "ArrowRight" : "ArrowLeft";
    const step = { [forward]: 1, [back]: -1, ArrowDown: 7, ArrowUp: -7 }[event.key];
    if (step === undefined) return;
    event.preventDefault();
    moved.current = true;
    setCursor(shiftIso(cursor, step));
  }

  const selectClass =
    "h-8 rounded-md border border-line bg-surface px-1.5 text-sm font-medium text-ink outline-none focus:border-brand";

  return (
    <div className="w-64">
      <div className="mb-2 flex items-center gap-1">
        <IconButton aria-label={t("calendar.previousMonth")} onClick={() => show(year, month - 1)}>
          <ChevronLeft className="size-4 rtl:rotate-180" aria-hidden="true" />
        </IconButton>
        <select
          aria-label={t("calendar.monthLabel")}
          value={month}
          onChange={(e) => show(year, Number(e.target.value))}
          className={`${selectClass} min-w-0 flex-1`}
        >
          {Array.from({ length: 12 }, (_, m) => (
            <option key={m} value={m}>
              {monthName.format(new Date(Date.UTC(2026, m, 1)))}
            </option>
          ))}
        </select>
        <select
          aria-label={t("calendar.yearLabel")}
          value={year}
          onChange={(e) => show(Number(e.target.value), month)}
          className={selectClass}
        >
          {years.map((y) => (
            <option key={y} value={y}>
              {y}
            </option>
          ))}
        </select>
        <IconButton aria-label={t("calendar.nextMonth")} onClick={() => show(year, month + 1)}>
          <ChevronRight className="size-4 rtl:rotate-180" aria-hidden="true" />
        </IconButton>
      </div>

      <div ref={grid} className="grid grid-cols-7 gap-0.5 text-center" onKeyDown={onKey}>
        {Array.from({ length: 7 }, (_, i) => (
          // 2026-01-03 is a Saturday.
          <span key={i} className="py-1 text-xs text-muted">
            {weekday.format(new Date(Date.UTC(2026, 0, 3 + i)))}
          </span>
        ))}
        {Array.from({ length: lastDay }, (_, i) => {
          const iso = isoOf(year, month, i + 1);
          return (
            <button
              key={iso}
              type="button"
              data-day={iso}
              tabIndex={iso === cursor ? 0 : -1}
              aria-label={fullDay.format(utc(iso))}
              aria-pressed={iso === chosen}
              onClick={() => onPick(iso)}
              style={i === 0 ? { gridColumnStart: blanks + 1 } : undefined}
              className={[
                "h-8 rounded-md text-sm outline-none focus-visible:ring-2 focus-visible:ring-brand",
                iso === chosen
                  ? "bg-brand font-semibold text-white"
                  : iso === today
                    ? "font-semibold text-brand hover:bg-brand-soft"
                    : "text-ink hover:bg-sunken",
              ].join(" ")}
            >
              <Num>{i + 1}</Num>
            </button>
          );
        })}
      </div>
    </div>
  );
}
