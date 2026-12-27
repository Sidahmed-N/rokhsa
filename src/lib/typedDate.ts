/**
 * Reading a date or an hour typed by hand.
 *
 * The browser's own boxes are not used: they are drawn in the browser's
 * language, so an English one showed "12/27/2026" and "08:30 AM" in a French
 * page, and a French one is all an Arabic page could get.
 *
 * Both return "" for an empty box and null for something unreadable, which is
 * never guessed: the caller hands it on as typed and the save is refused.
 */

function plainDigits(text: string): string {
  return text.replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x660)).trim();
}

/** "27/12/2026", "27-12-2026" or "27122026" → "2026-12-27". */
export function parseTypedDate(typed: string): string | null {
  const text = plainDigits(typed);
  if (text === "") return "";
  const m =
    /^(\d{1,2})[/.\-\s]+(\d{1,2})[/.\-\s]+(\d{4})$/.exec(text) ?? /^(\d{2})(\d{2})(\d{4})$/.exec(text);
  if (!m) return null;
  const [day, month, year] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const date = new Date(Date.UTC(year, month - 1, day));
  if (year < 1000 || date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day) return null;
  return date.toISOString().slice(0, 10);
}

/** "8", "8h30", "8:30" or "0830" → "08:30". */
export function parseTypedTime(typed: string): string | null {
  const text = plainDigits(typed);
  if (text === "") return "";
  const m =
    /^(\d{1,2})\s*(?:[:hH.]\s*(\d{2})?)?$/.exec(text) ?? /^(\d{1,2})(\d{2})$/.exec(text);
  if (!m) return null;
  const [hour, minute] = [Number(m[1]), Number(m[2] ?? 0)];
  if (hour > 23 || minute > 59) return null;
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

/** Puts the slashes in while the digits are typed; never while erasing. */
export function withSlashes(next: string, previous: string): string {
  if (next.length <= previous.length) return next;
  const tidy = next.replace(/\/{2,}/g, "/");
  return /^\d{2}$/.test(tidy) || /^\d{2}\/\d{2}$/.test(tidy) ? `${tidy}/` : tidy;
}
