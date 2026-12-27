import { useTranslation } from "react-i18next";
import { MonitorPlay } from "lucide-react";

/**
 * Says, on every page of the online demo, that it is one: a visitor should
 * never mistake it for a school's real data, nor type a school's real data
 * into it.
 */
export default function DemoBanner() {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      className="mb-5 flex items-center gap-3 rounded-lg border border-brand/30 bg-brand-soft px-4 py-3"
    >
      <MonitorPlay className="size-4 shrink-0 text-brand" aria-hidden="true" />
      <p className="text-sm text-ink">
        <span className="font-medium">{t("demo.title")}</span> · {t("demo.banner")}
        {/* A phone shows the whole app at a PC's width (vite.config.ts), which
            is small upright and comfortable on its side. */}
        <span className="mt-1 hidden text-3xl font-medium pointer-coarse:portrait:block">
          {t("demo.rotate")}
        </span>
      </p>
    </div>
  );
}
