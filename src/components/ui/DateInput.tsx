import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { CalendarDays, Clock } from "lucide-react";

import { Num } from "@/components/Num";
import MonthPicker from "@/components/ui/MonthPicker";
import Popup from "@/components/ui/Popup";
import { formatDay } from "@/lib/dates";
import { parseTypedDate, parseTypedTime, withSlashes } from "@/lib/typedDate";

const FIRST_HOUR = 7;
const LAST_HOUR = 18;

/**
 * A date or an hour: typed, or picked from the panel beside it. Always
 * JJ/MM/AAAA and 24 h, in the app's language on any PC (see lib/typedDate).
 *
 * Something unreadable is passed on exactly as typed, so that saving is
 * refused with a message. Dropping it would save a candidate with no birth
 * date and tell nobody. `onlyComplete` is for a filter, which has no save.
 */
export default function DateInput({
  kind,
  value,
  onChange,
  className,
  onlyComplete = false,
}: {
  kind: "date" | "time";
  /** ISO YYYY-MM-DD, or HH:MM. */
  value: string;
  onChange: (next: string) => void;
  className?: string | undefined;
  onlyComplete?: boolean | undefined;
}) {
  const { t } = useTranslation();
  const field = useRef<HTMLDivElement>(null);
  /** What is being typed; null shows the value itself. */
  const [draft, setDraft] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);

  const isDate = kind === "date";
  const parse = isDate ? parseTypedDate : parseTypedTime;
  const shown = draft ?? (isDate && /^\d{4}-\d{2}-\d{2}$/.test(value) ? formatDay(value) : value);

  function type(next: string) {
    const text = isDate ? withSlashes(next, shown) : next;
    setDraft(text);
    const read = parse(text);
    if (read === null || read === "") {
      if (!onlyComplete) onChange(read ?? text);
    } else {
      onChange(read);
    }
  }

  function pick(next: string) {
    setDraft(null);
    setOpen(false);
    onChange(next);
  }

  const Icon = isDate ? CalendarDays : Clock;
  const label = t(isDate ? "common.pickDate" : "common.pickTime");

  return (
    <div ref={field} className="relative">
      <input
        type="text"
        inputMode="numeric"
        autoComplete="off"
        dir="ltr"
        value={shown}
        placeholder={isDate ? t("common.datePlaceholder") : "08:30"}
        onChange={(e) => type(e.target.value)}
        onBlur={() => setDraft(null)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className={className}
        style={{ paddingRight: "2.25rem" }}
      />
      <span dir="ltr" className="absolute inset-y-0 end-0 flex items-center pe-1.5">
        <button
          type="button"
          tabIndex={-1}
          aria-label={label}
          title={label}
          onClick={() => setOpen((was) => !was)}
          className="rounded p-1 text-faint hover:bg-sunken hover:text-ink"
        >
          <Icon className="size-4" aria-hidden="true" />
        </button>
      </span>
      {open && (
        <Popup anchor={field} onClose={close} label={label}>
          {isDate ? (
            <MonthPicker value={value} onPick={pick} />
          ) : (
            <div className="grid grid-cols-4 gap-1" dir="ltr">
              {Array.from({ length: (LAST_HOUR - FIRST_HOUR + 1) * 2 }, (_, i) => {
                const time = `${String(FIRST_HOUR + Math.floor(i / 2)).padStart(2, "0")}:${i % 2 ? "30" : "00"}`;
                return (
                  <button
                    key={time}
                    type="button"
                    onClick={() => pick(time)}
                    className={[
                      "rounded-md px-2.5 py-1 text-sm",
                      time === value ? "bg-brand font-semibold text-white" : "text-ink hover:bg-sunken",
                    ].join(" ")}
                  >
                    <Num>{time}</Num>
                  </button>
                );
              })}
            </div>
          )}
        </Popup>
      )}
    </div>
  );
}
