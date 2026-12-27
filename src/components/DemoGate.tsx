import { useEffect, useState, type ReactNode } from "react";

import Logo from "@/components/Logo";
import i18next from "@/i18n";
import { appVersion } from "@/lib/tauri";

const RETRY_MS = 2_000;

/**
 * Online demo only: holds the app back until its engine answers.
 *
 * The free server behind the demo sleeps at night and takes about a minute to
 * wake. Without this the visitor would look at an empty page. It also asks one
 * question before the screens ask ten at once: the first answer is what gives
 * a new visitor his cookie, and so his own copy of the demo school.
 */
export default function DemoGate({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const [slow, setSlow] = useState(false);

  useEffect(() => {
    let stopped = false;
    let timer = 0;
    let refused = 0;
    const slowTimer = window.setTimeout(() => setSlow(true), 1_500);

    const ask = async () => {
      try {
        await appVersion();
        if (!stopped) setReady(true);
        return;
      } catch (e) {
        if (stopped) return;
        const code = (e as { code?: string } | null)?.code;
        // The first refusal hands over the cookie. A second one means the
        // browser blocks cookies: let the screens open and say so.
        if (code === "demo.noSession") {
          refused += 1;
          if (refused > 1) setReady(true);
          else void ask();
          return;
        }
      }
      timer = window.setTimeout(() => void ask(), RETRY_MS);
    };
    void ask();

    return () => {
      stopped = true;
      window.clearTimeout(timer);
      window.clearTimeout(slowTimer);
    };
  }, []);

  if (ready) return children;

  // Both languages: this comes before the visitor has chosen one.
  const fr = i18next.getFixedT("fr");
  const ar = i18next.getFixedT("ar");
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-4 bg-rail p-8 text-center">
      <Logo className="size-28 animate-pulse motion-reduce:animate-none" />
      {slow && (
        <div role="status" className="text-2xl text-ink">
          <p lang="fr" dir="ltr">
            {fr("demo.waking")}
          </p>
          <p lang="ar" dir="rtl" className="mt-2">
            {ar("demo.waking")}
          </p>
        </div>
      )}
    </div>
  );
}
