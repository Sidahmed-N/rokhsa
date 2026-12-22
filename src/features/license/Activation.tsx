import { useState } from "react";
import i18next from "i18next";
import { useTranslation } from "react-i18next";
import { Check, Copy, KeyRound, Lock } from "lucide-react";

import Logo from "@/components/Logo";
import { Num } from "@/components/Num";
import Button from "@/components/ui/Button";
import { isAppError } from "@/lib/candidates";
import { activateApp, type LicenseStatus } from "@/lib/license";

/**
 * Asks for this PC's activation key the first time the app starts on it.
 *
 * The school sends the PC number shown here to the seller with its payment,
 * and pastes back the key it receives. Shown before the welcome screen, so
 * in both languages: nobody has chosen one yet.
 *
 * "Continue read-only" is always offered. A copy that lost its unlock (a new
 * Windows, a new PC) still holds the school's records, and those are never
 * hidden: it opens, shows everything, and can be backed up. Rust refuses the
 * writes.
 */
export function ActivationScreen({
  pcCode,
  onUnlocked,
  onReadOnly,
}: {
  pcCode: string;
  onUnlocked: (status: LicenseStatus) => void;
  onReadOnly: () => void;
}) {
  const fr = i18next.getFixedT("fr");
  const ar = i18next.getFixedT("ar");
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit() {
    if (!key.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      onUnlocked(await activateApp(key));
    } catch (raw: unknown) {
      const code = isAppError(raw) ? raw.code : "";
      setError(
        code === "license.invalidKey" || code === "license.otherPc" ? code : "license.failed",
      );
    } finally {
      setBusy(false);
    }
  }

  function copy() {
    void navigator.clipboard?.writeText(pcCode).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    });
  }

  const both = (k: string) => (
    <>
      <span className="block" dir="ltr" lang="fr">
        {fr(k)}
      </span>
      <span className="block" dir="rtl" lang="ar">
        {ar(k)}
      </span>
    </>
  );

  return (
    <div className="fixed inset-0 z-[70] flex items-center justify-center overflow-y-auto bg-canvas p-6">
      <div className="w-full max-w-md rounded-2xl border border-line bg-surface px-8 py-9 text-center shadow-overlay">
        <Logo className="mx-auto size-16" />
        <h1 className="mt-5 text-lg font-semibold tracking-tight text-ink">
          {both("license.title")}
        </h1>
        <p className="mt-3 text-sm text-muted">{both("license.explain")}</p>

        {/* The number the school sends. Large and copyable: it is read out
            over the phone or pasted into WhatsApp. */}
        <div className="mt-6 rounded-xl border border-line bg-sunken px-4 py-3">
          <p className="text-xs font-medium text-muted">
            {fr("license.pcLabel")} · <span lang="ar">{ar("license.pcLabel")}</span>
          </p>
          <div className="mt-1.5 flex items-center justify-center gap-3">
            <span className="font-mono text-2xl font-semibold tracking-widest text-ink">
              <Num>{pcCode}</Num>
            </span>
            <button
              type="button"
              onClick={copy}
              title={`${fr("license.copy")} · ${ar("license.copy")}`}
              aria-label={`${fr("license.copy")} · ${ar("license.copy")}`}
              className="rounded-md p-1.5 text-muted transition-colors hover:bg-surface hover:text-ink"
            >
              {copied ? (
                <Check className="size-4 text-ok" aria-hidden="true" />
              ) : (
                <Copy className="size-4" aria-hidden="true" />
              )}
            </button>
          </div>
        </div>

        <form
          className="mt-6"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <label className="mb-1.5 flex items-center justify-center gap-1.5 text-xs font-medium text-muted">
            <KeyRound className="size-3.5" aria-hidden="true" />
            {fr("license.keyLabel")} · <span lang="ar">{ar("license.keyLabel")}</span>
          </label>
          {/* A key is long and only ever pasted, so a box that shows all of it:
              a cut-off key is the commonest mistake, and this makes it visible. */}
          <textarea
            autoFocus
            rows={4}
            autoComplete="off"
            spellCheck={false}
            dir="ltr"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            placeholder={`${fr("license.keyPlaceholder")} · ${ar("license.keyPlaceholder")}`}
            aria-label={`${fr("license.keyLabel")} · ${ar("license.keyLabel")}`}
            className="w-full resize-none rounded-lg border border-line-strong bg-surface px-3 py-2 font-mono text-xs break-all outline-none placeholder:font-sans placeholder:text-faint focus:border-brand focus:ring-2 focus:ring-brand-soft"
          />
          {error && (
            <p role="alert" className="mt-2 text-sm text-owed">
              {both(error)}
            </p>
          )}
          <Button
            type="submit"
            variant="primary"
            className="mt-4 w-full"
            disabled={busy || !key.trim()}
          >
            {fr("license.unlock")} · <span lang="ar">{ar("license.unlock")}</span>
          </Button>
        </form>

        <button
          type="button"
          onClick={onReadOnly}
          className="mt-5 text-xs text-muted underline-offset-2 hover:text-ink hover:underline"
        >
          {fr("license.readOnly")} · <span lang="ar">{ar("license.readOnly")}</span>
        </button>
      </div>
    </div>
  );
}

/** Shown above every page while the app is open read-only. */
export function ReadOnlyBanner({ onUnlock }: { onUnlock: () => void }) {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      className="mb-5 flex flex-wrap items-center gap-3 rounded-lg border border-warn/40 bg-warn-soft px-4 py-3"
    >
      <Lock className="size-4 shrink-0 text-warn" aria-hidden="true" />
      <p className="text-sm text-ink">{t("license.readOnlyBanner")}</p>
      <Button size="sm" className="ms-auto" onClick={onUnlock}>
        {t("license.unlock")}
      </Button>
    </div>
  );
}
