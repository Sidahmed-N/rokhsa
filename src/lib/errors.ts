import i18next from "@/i18n";
import { isAppError } from "@/lib/candidates";

/**
 * What to tell the user about any failure, always in the app's language.
 *
 * A failure we have no sentence for (the browser's own, a plugin's) is in
 * English, so it goes to the console and the user reads "error.internal".
 */
export function errorText(raw: unknown): string {
  if (isAppError(raw) && i18next.exists(raw.code)) return i18next.t(raw.code);
  console.error(raw);
  return i18next.t("error.internal");
}
