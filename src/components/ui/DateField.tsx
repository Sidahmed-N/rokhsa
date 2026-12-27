import { useCallback, useRef, useState } from "react";
import { CalendarDays } from "lucide-react";

import MonthPicker from "@/components/ui/MonthPicker";
import Popup from "@/components/ui/Popup";
import { currentLanguage } from "@/i18n";

/**
 * A date that reads in full, in the app's language ("mar. 5 janvier 2027"),
 * and opens a calendar when clicked. For moving through days; a date to be
 * typed is a DateInput.
 */
export default function DateField({
  value,
  onChange,
  className,
  "aria-label": ariaLabel,
}: {
  /** ISO YYYY-MM-DD. */
  value: string;
  onChange: (iso: string) => void;
  className?: string | undefined;
  "aria-label"?: string | undefined;
}) {
  const field = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);

  const [y, m, d] = value.split("-").map(Number);
  const text = Number.isFinite(y)
    ? new Intl.DateTimeFormat(currentLanguage() === "ar" ? "ar-DZ" : "fr-DZ", {
        weekday: "short",
        day: "numeric",
        month: "long",
        year: "numeric",
      }).format(new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1))
    : value;

  return (
    <>
      <button
        ref={field}
        type="button"
        aria-label={ariaLabel ? `${ariaLabel} : ${text}` : undefined}
        onClick={() => setOpen((was) => !was)}
        className={[
          "inline-flex h-9 items-center gap-2 rounded-md border border-line-strong outline-none",
          "bg-surface px-3 text-sm shadow-card focus-visible:border-brand",
          className ?? "",
        ]
          .filter(Boolean)
          .join(" ")}
      >
        <CalendarDays className="size-4 shrink-0 text-faint" aria-hidden="true" />
        {/* `num` keeps the digits from being reordered by the bidi algorithm
            when the month name is Arabic. */}
        <span className="num font-medium whitespace-nowrap text-ink">{text}</span>
      </button>
      {open && (
        <Popup anchor={field} onClose={close} label={ariaLabel ?? text}>
          <MonthPicker
            value={value}
            onPick={(iso) => {
              setOpen(false);
              onChange(iso);
            }}
          />
        </Popup>
      )}
    </>
  );
}
