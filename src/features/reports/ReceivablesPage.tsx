import { useCallback, useEffect, useRef, useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";

import { Search, Wallet } from "lucide-react";

import { DateText, Money, Num } from "@/components/Num";
import Button from "@/components/ui/Button";
import { Pager, usePaged } from "@/components/ui/Pager";
import { Card, EmptyState, ErrorNote, PageHeader } from "@/components/ui/Surface";
import { errorText } from "@/lib/errors";
import { personName } from "@/lib/names";
import {
  getReceivables,
  STALE_DAYS,
  type Receivables,
  type ReceivableRow,
} from "@/lib/reports";
import { isDesktop } from "@/lib/tauri";
import { TakePaymentDialog } from "@/features/training/TrainingDialogs";

/** Rows per page. Same as the candidate list, so the two feel alike. */
const PAGE_SIZE = 50;


/**
 * Who owes money.
 *
 * This is the screen an owner opens the app for, and the one to lead a demo
 * with: a school cannot answer "how much am I owed?" from its notebooks
 * without adding up pages.
 */
export default function ReceivablesPage() {
  const { t } = useTranslation();

  const [data, setData] = useState<Receivables | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [onlyStale, setOnlyStale] = useState(false);
  const [query, setQuery] = useState("");
  const [debounced, setDebounced] = useState("");
  /** The search the rows on screen answer, which trails what is being typed. */
  const [shownFor, setShownFor] = useState("");
  const latestRequest = useRef(0);
  /**
   * The row being paid.
   *
   * This page was a report you read, which meant collecting a debt started by
   * leaving the list of debts. An owner working down it on a Thursday went
   * out to the candidate file and back for every single person.
   */
  const [payingFor, setPayingFor] = useState<ReceivableRow | null>(null);

  // Debounce so a fast typist doesn't fire a query per keystroke on a weak PC.
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(query.trim()), 250);
    return () => clearTimeout(timer);
  }, [query]);

  const refresh = useCallback(async () => {
    // A slow answer to an earlier search must not replace a newer one.
    const request = ++latestRequest.current;
    if (!isDesktop()) {
      setError(t("candidates.needsDesktop"));
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const result = await getReceivables(debounced);
      if (request !== latestRequest.current) return;
      setData(result);
      setShownFor(debounced);
      setError(null);
    } catch (raw: unknown) {
      if (request !== latestRequest.current) return;
      setError(errorText(raw));
    } finally {
      if (request === latestRequest.current) setLoading(false);
    }
  }, [debounced, t]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const rows = (data?.rows ?? []).filter(
    (row) => !onlyStale || (row.daysSincePayment ?? 0) >= STALE_DAYS,
  );
  // The total owed above stays a sum over EVERY debtor; only the table pages.
  // Another search or the "only stale" filter is a different list, so it starts over.
  const { pageItems, pager } = usePaged(rows, PAGE_SIZE, `${onlyStale}|${shownFor}`);

  return (
    <div>
      <PageHeader title={t("receivables.title")} />

      {error && <ErrorNote>{error}</ErrorNote>}

      {/* The number the owner came for. */}
      <Card className="mb-4">
        <div className="grid gap-4 sm:grid-cols-2">
          <div>
            <p className="text-xs font-medium tracking-wide text-muted uppercase">
              {t("receivables.totalOwed")}
            </p>
            {/* The size on the paragraph: a `block` amount is laid out left to
                right, so in Arabic it left its own heading. */}
            <p className="mt-1 text-3xl font-semibold tracking-tight text-owed">
              <Money centimes={data?.totalOwedCentimes ?? 0} />
            </p>
          </div>
          <div className="sm:text-end">
            <p className="text-xs font-medium tracking-wide text-muted uppercase">
              {t("receivables.owingCount")}
            </p>
            <p className="mt-1 text-3xl font-semibold tracking-tight text-ink">
              <Num>{data?.enrollmentsOwing ?? 0}</Num>
            </p>
          </div>
        </div>
      </Card>

      <div className="mb-4 flex flex-wrap items-center gap-3">
        <div className="relative w-full max-w-md">
          <Search
            className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-faint"
            aria-hidden="true"
          />
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("candidates.searchPlaceholder")}
            aria-label={t("candidates.searchPlaceholder")}
            className="h-9 w-full rounded-md border border-line-strong bg-surface ps-9 pe-3 text-sm shadow-card outline-none transition-colors placeholder:text-faint focus:border-brand focus:ring-2 focus:ring-brand-soft"
          />
        </div>
      <label className="inline-flex cursor-pointer items-center gap-2 text-sm text-ink-soft">
        <input
          type="checkbox"
          checked={onlyStale}
          onChange={(e) => setOnlyStale(e.target.checked)}
          className="size-4 accent-[oklch(0.52_0.16_258)]"
        />
        {t("receivables.onlyStale", { days: STALE_DAYS })}
      </label>
      </div>

      {/* Only the first load: a line appearing at each search made the table jump. */}
      {loading && !data && <p className="text-sm text-muted">{t("common.loading")}</p>}

      {!loading && rows.length === 0 ? (
        <EmptyState
          icon={<Wallet className="size-5" aria-hidden="true" />}
          title={
            shownFor
              ? t("receivables.noMatches")
              : onlyStale
                ? t("receivables.noStale")
                : t("receivables.nobodyOwes")
          }
        />
      ) : (
      <Card flush className="overflow-hidden">
        <table className="data-table">
          <thead>
            <tr>
              <th>{t("candidates.colName")}</th>
              <th>{t("candidates.colPhone")}</th>
              <th className="text-end">{t("enrollments.totalDue")}</th>
              <th className="text-end">{t("enrollments.paid")}</th>
              <th className="text-end">{t("enrollments.balance")}</th>
              <th>
                {t("receivables.lastPayment")}
              </th>
              <th className="text-end" />
            </tr>
          </thead>
          <tbody>
            {pageItems.map((row) => {
              const stale = (row.daysSincePayment ?? 0) >= STALE_DAYS;
              return (
                <tr key={row.enrollmentId}>
                  <td>
                    <Link
                      to={`/candidates/${row.candidateId}`}
                      className="font-medium text-ink hover:text-brand hover:underline"
                    >
                      {personName(row)}
                    </Link>
                  </td>
                  <td>
                    {row.phone ? <Num>{row.phone}</Num> : <span className="text-faint">—</span>}
                  </td>
                  <td className="text-end">
                    <Money centimes={row.totalDueCentimes} whole />
                  </td>
                  <td className="text-end">
                    <Money centimes={row.paidCentimes} whole />
                  </td>
                  <td className="text-end">
                    <Money centimes={row.balanceCentimes} className="font-semibold text-owed" />
                  </td>
                  <td>
                    {row.lastPaymentOn ? (
                      <DateText value={row.lastPaymentOn} />
                    ) : (
                      <span className="text-muted">{t("receivables.never")}</span>
                    )}
                    {row.daysSincePayment !== null && (
                      <span className={["ms-2 text-xs", stale ? "text-owed" : "text-muted"].join(" ")}>
                        <Num>{row.daysSincePayment}</Num> {t("receivables.daysAgo")}
                      </span>
                    )}
                  </td>
                  <td className="text-end">
                    <Button
                      variant="primary"
                      size="sm"
                      className="whitespace-nowrap"
                      onClick={() => setPayingFor(row)}
                    >
                      {t("payments.take")}
                    </Button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </Card>
      )}

      <Pager {...pager} />

      {/* Paying closes the dialog and reloads the list, so a settled
          candidate disappears from it. That is the feedback: the row you
          were chasing is gone. */}
      {payingFor && (
        <TakePaymentDialog
          enrollmentId={payingFor.enrollmentId}
          balanceCentimes={payingFor.owed.training}
          examFeesOwedCentimes={payingFor.owed.exams}
          onClose={() => setPayingFor(null)}
          onDone={() => {
            setPayingFor(null);
            void refresh();
          }}
        />
      )}
    </div>
  );
}
