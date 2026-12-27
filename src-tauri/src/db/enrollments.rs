//! Enrolment, and the summary that pulls money and hours together.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Sqlite, SqliteConnection, SqlitePool};

use crate::db::{fees, lessons, payments};
use crate::domain::money::{
    balance, extra_hour_charge, progress, split_owed, Centimes, Charges, OwedSplit, Progress,
};
use crate::error::AppError;

#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Enrollment {
    pub id: i64,
    pub candidate_id: i64,
    pub category_code: String,
    pub enrolled_on: String,
    pub agreed_price_centimes: i64,
    pub extra_hour_price_centimes: i64,
    pub theory_hours_target: i64,
    pub practical_hours_target: i64,
    pub discount_centimes: i64,
    pub discount_reason: String,
    pub status: String,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnrollmentInput {
    pub category_code: String,
    pub enrolled_on: String,
    pub agreed_price_centimes: i64,
    pub extra_hour_price_centimes: i64,
    pub theory_hours_target: i64,
    pub practical_hours_target: i64,
    pub discount_centimes: i64,
    pub discount_reason: String,
    pub status: String,
    pub notes: String,
}

/// Everything a screen needs about one enrolment, all DERIVED.
///
/// Nothing in here is stored: balances and progress are computed on every read
/// because a stored total drifts, and one wrong money figure destroys trust in
/// the whole application.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrollmentSummary {
    pub enrollment: Enrollment,
    pub category_name_fr: String,
    pub category_name_ar: String,
    pub theory: Progress,
    pub practical: Progress,
    pub minutes: lessons::MinutesByKind,
    pub charges: Charges,
    /// agreed price − discount + extra hours. Computed here so the frontend
    /// never does money arithmetic of its own.
    pub total_due_centimes: Centimes,
    pub paid_centimes: Centimes,
    pub balance_centimes: Centimes,
    /// The balance said by where it comes from: training or exam fees.
    pub owed: OwedSplit,
}

pub const STATUSES: [&str; 6] = [
    "forming",
    "ready",
    "presented",
    "passed",
    "failed",
    "withdrawn",
];

const COLUMNS: &str = "id, candidate_id, category_code, enrolled_on, agreed_price_centimes, \
     extra_hour_price_centimes, theory_hours_target, practical_hours_target, \
     discount_centimes, discount_reason, status, notes, created_at, updated_at";

fn validate(input: &EnrollmentInput) -> Result<(), AppError> {
    if input.category_code.trim().is_empty() {
        return Err(AppError::field("enrollments.error.categoryRequired", "categoryCode"));
    }
    if input.agreed_price_centimes < 0 {
        return Err(AppError::field("enrollments.error.priceNegative", "agreedPrice"));
    }
    if input.discount_centimes < 0 {
        return Err(AppError::field("enrollments.error.discountNegative", "discount"));
    }
    if input.discount_centimes > input.agreed_price_centimes {
        return Err(AppError::field("enrollments.error.discountTooLarge", "discount"));
    }
    if input.extra_hour_price_centimes < 0 {
        return Err(AppError::field("enrollments.error.priceNegative", "extraHourPrice"));
    }
    if !input.status.is_empty() && !STATUSES.contains(&input.status.as_str()) {
        return Err(AppError::field("enrollments.error.statusInvalid", "status"));
    }
    Ok(())
}

pub async fn get<'e, E>(exec: E, id: i64) -> Result<Enrollment, AppError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    let sql = format!("SELECT {COLUMNS} FROM enrollments WHERE id = ?1 AND deleted_at IS NULL");
    sqlx::query_as::<_, Enrollment>(&sql)
        .bind(id)
        .fetch_optional(exec)
        .await?
        .ok_or(AppError::NotFound)
}

pub async fn list_for_candidate(
    pool: &SqlitePool,
    candidate_id: i64,
) -> Result<Vec<Enrollment>, AppError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM enrollments
         WHERE candidate_id = ?1 AND deleted_at IS NULL
         ORDER BY enrolled_on DESC, id DESC"
    );
    Ok(sqlx::query_as::<_, Enrollment>(&sql)
        .bind(candidate_id)
        .fetch_all(pool)
        .await?)
}

/// Defaults from the school's price list, for pre-filling the enrolment form.
///
/// These are COPIED into the enrolment on save, never referenced afterwards.
async fn category_defaults<'e, E>(
    exec: E,
    code: &str,
) -> Result<(String, String, i64, i64, i64), AppError>
where
    E: sqlx::Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, (String, String, i64, i64, i64)>(
        "SELECT name_fr, name_ar, theory_hours_target, practical_hours_target,
                default_price_centimes
         FROM licence_categories WHERE code = ?1",
    )
    .bind(code)
    .fetch_optional(exec)
    .await?
    .ok_or(AppError::field(
        "enrollments.error.categoryUnknown",
        "categoryCode",
    ))
}

pub async fn create(
    pool: &SqlitePool,
    candidate_id: i64,
    input: &EnrollmentInput,
) -> Result<Enrollment, AppError> {
    let mut conn = pool.acquire().await?;
    create_in(&mut conn, candidate_id, input).await
}

/// `create` on a connection the caller owns: inside the transaction that
/// registers a new candidate (`registration::register`).
pub(crate) async fn create_in(
    conn: &mut SqliteConnection,
    candidate_id: i64,
    input: &EnrollmentInput,
) -> Result<Enrollment, AppError> {
    validate(input)?;

    let code = input.category_code.trim();
    let (_, _, default_theory, default_practical, default_price) =
        category_defaults(&mut *conn, code).await?;

    // Snapshot: fall back to the price list only where the form left a field
    // at zero, then never consult it again for this enrolment.
    let price = if input.agreed_price_centimes > 0 {
        input.agreed_price_centimes
    } else {
        default_price
    };
    let theory_target = if input.theory_hours_target > 0 {
        input.theory_hours_target
    } else {
        default_theory
    };
    let practical_target = if input.practical_hours_target > 0 {
        input.practical_hours_target
    } else {
        default_practical
    };

    let now = Utc::now().to_rfc3339();
    let enrolled_on = if input.enrolled_on.trim().is_empty() {
        Utc::now().date_naive().format("%Y-%m-%d").to_string()
    } else {
        input.enrolled_on.trim().to_string()
    };
    let status = if input.status.is_empty() {
        "forming".to_string()
    } else {
        input.status.clone()
    };

    let row: (i64,) = sqlx::query_as(
        "INSERT INTO enrollments
            (candidate_id, category_code, enrolled_on, agreed_price_centimes,
             extra_hour_price_centimes, theory_hours_target, practical_hours_target,
             discount_centimes, discount_reason, status, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)
         RETURNING id",
    )
    .bind(candidate_id)
    .bind(code)
    .bind(&enrolled_on)
    .bind(price)
    .bind(input.extra_hour_price_centimes)
    .bind(theory_target)
    .bind(practical_target)
    .bind(input.discount_centimes)
    .bind(input.discount_reason.trim())
    .bind(&status)
    .bind(input.notes.trim())
    .bind(&now)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            AppError::Duplicate("enrollments.error.alreadyEnrolled")
        } else {
            AppError::Database(e)
        }
    })?;

    get(&mut *conn, row.0).await
}

pub async fn update(
    pool: &SqlitePool,
    id: i64,
    input: &EnrollmentInput,
) -> Result<Enrollment, AppError> {
    validate(input)?;
    let existing = get(pool, id).await?;
    let now = Utc::now().to_rfc3339();

    let status = if input.status.is_empty() {
        existing.status.clone()
    } else {
        input.status.clone()
    };

    sqlx::query(
        "UPDATE enrollments SET
            agreed_price_centimes = ?1, extra_hour_price_centimes = ?2,
            theory_hours_target = ?3, practical_hours_target = ?4,
            discount_centimes = ?5, discount_reason = ?6, status = ?7,
            notes = ?8, updated_at = ?9,
            withdrawn_at = CASE WHEN ?7 = 'withdrawn' THEN COALESCE(withdrawn_at, ?9) END
         WHERE id = ?10 AND deleted_at IS NULL",
    )
    .bind(input.agreed_price_centimes)
    .bind(input.extra_hour_price_centimes)
    .bind(input.theory_hours_target)
    .bind(input.practical_hours_target)
    .bind(input.discount_centimes)
    .bind(input.discount_reason.trim())
    .bind(&status)
    .bind(input.notes.trim())
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;

    get(pool, id).await
}

/// What the owner can correct on an enrolment after it is made.
///
/// Narrower than `update` on purpose: the screen shows a price, a discount,
/// the date and whether the candidate dropped out, and only those change.
/// Sending the whole row from the screen would overwrite the hour targets and
/// the extra-hour price with whatever the form happened to hold.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnrollmentRevision {
    pub enrolled_on: String,
    pub agreed_price_centimes: Centimes,
    pub discount_centimes: Centimes,
    pub discount_reason: String,
    /// The candidate stopped coming. The enrolment leaves Créances; its
    /// payments stay in the books.
    pub withdrawn: bool,
}

/// Correct an enrolment: a mistyped price, a discount given later, the real
/// start date of a candidate brought over from paper, or a dropout.
///
/// Money, so it writes an audit row (before and after) in the same
/// transaction as the change. Nothing is refused for being unusual: a price
/// below what was already paid is allowed, and the file then shows the
/// difference as owed back to the candidate.
pub async fn revise(
    pool: &SqlitePool,
    id: i64,
    revision: &EnrollmentRevision,
) -> Result<Enrollment, AppError> {
    let before = get(pool, id).await?;

    if revision.agreed_price_centimes < 0 {
        return Err(AppError::field("enrollments.error.priceNegative", "agreedPrice"));
    }
    if revision.discount_centimes < 0 {
        return Err(AppError::field("enrollments.error.discountNegative", "discount"));
    }
    if revision.discount_centimes > revision.agreed_price_centimes {
        return Err(AppError::field("enrollments.error.discountTooLarge", "discount"));
    }
    let enrolled_on = revision.enrolled_on.trim();
    if chrono::NaiveDate::parse_from_str(enrolled_on, "%Y-%m-%d").is_err() {
        return Err(AppError::field("enrollments.error.dateInvalid", "enrolledOn"));
    }

    // Dropping out is a status of its own; coming back returns to training,
    // whatever the enrolment said before it was marked.
    let status = if revision.withdrawn {
        "withdrawn".to_string()
    } else if before.status == "withdrawn" {
        "forming".to_string()
    } else {
        before.status.clone()
    };

    let now = Utc::now().to_rfc3339();
    let mut tx = crate::db::begin_write(pool).await?;
    sqlx::query(
        "UPDATE enrollments SET
            enrolled_on = ?1, agreed_price_centimes = ?2, discount_centimes = ?3,
            discount_reason = ?4, status = ?5, updated_at = ?6,
            withdrawn_at = CASE WHEN ?5 = 'withdrawn' THEN COALESCE(withdrawn_at, ?6) END
         WHERE id = ?7 AND deleted_at IS NULL",
    )
    .bind(enrolled_on)
    .bind(revision.agreed_price_centimes)
    .bind(revision.discount_centimes)
    .bind(revision.discount_reason.trim())
    .bind(&status)
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;

    let after_sql = format!("SELECT {COLUMNS} FROM enrollments WHERE id = ?1");
    let after = sqlx::query_as::<_, Enrollment>(&after_sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO audit_log (at, entity_type, entity_id, action, before_json, after_json)
         VALUES (?1, 'enrollment', ?2, 'revise', ?3, ?4)",
    )
    .bind(&now)
    .bind(id.to_string())
    .bind(serde_json::to_string(&before).ok())
    .bind(serde_json::to_string(&after).ok())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(after)
}

/// Soft delete an enrolment.
///
/// Refused once a payment exists against it, for the same reason as a
/// candidate: a receipt has been handed over, and deleting it would silently
/// drop the balance out of the receivables total. Mark it `withdrawn` instead —
/// that takes it off the chase list and keeps the money visible.
///
/// Cascades to its lessons so no hours are left attached to nothing.
pub async fn soft_delete(pool: &SqlitePool, id: i64) -> Result<(), AppError> {
    // Confirm it exists and is live before anything else.
    get(pool, id).await?;

    let payments: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM payments WHERE enrollment_id = ?1")
            .bind(id)
            .fetch_one(pool)
            .await?;

    if payments.0 > 0 {
        return Err(AppError::validation("enrollments.error.hasPayments"));
    }

    let now = Utc::now().to_rfc3339();
    let mut tx = crate::db::begin_write(pool).await?;

    sqlx::query(
        "UPDATE lessons SET deleted_at = ?1, updated_at = ?1
         WHERE enrollment_id = ?2 AND deleted_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;

    crate::db::exams::remove_all_for_enrollment(&mut tx, id, &now).await?;

    sqlx::query(
        "UPDATE enrollments SET deleted_at = ?1, updated_at = ?1
         WHERE id = ?2 AND deleted_at IS NULL",
    )
    .bind(&now)
    .bind(id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(())
}

/// Compute everything a screen shows about an enrolment.
pub async fn summary(pool: &SqlitePool, id: i64) -> Result<EnrollmentSummary, AppError> {
    let enrollment = get(pool, id).await?;

    let names: (String, String) = sqlx::query_as(
        "SELECT name_fr, name_ar FROM licence_categories WHERE code = ?1",
    )
    .bind(&enrollment.category_code)
    .fetch_optional(pool)
    .await?
    .unwrap_or((enrollment.category_code.clone(), enrollment.category_code.clone()));

    let minutes = lessons::minutes_by_kind(pool, id).await?;
    let paid = payments::total_for_enrollment(pool, id).await?;

    let charges = Charges {
        agreed_price: enrollment.agreed_price_centimes,
        discount: enrollment.discount_centimes,
        extra_hours: extra_hour_charge(
            minutes.practical(),
            enrollment.practical_hours_target,
            enrollment.extra_hour_price_centimes,
        ),
        exam_fees: fees::total_for_enrollment(pool, id).await?,
    };
    let owed_now = balance(&charges, paid);

    Ok(EnrollmentSummary {
        owed: split_owed(owed_now, fees::unpaid_for_enrollment(pool, id).await?),
        theory: progress(minutes.theory, enrollment.theory_hours_target),
        practical: progress(minutes.practical(), enrollment.practical_hours_target),
        category_name_fr: names.0,
        category_name_ar: names.1,
        minutes,
        balance_centimes: owed_now,
        total_due_centimes: charges.total_due(),
        charges,
        paid_centimes: paid,
        enrollment,
    })
}

pub async fn summaries_for_candidate(
    pool: &SqlitePool,
    candidate_id: i64,
) -> Result<Vec<EnrollmentSummary>, AppError> {
    let rows = list_for_candidate(pool, candidate_id).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(summary(pool, row.id).await?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::candidates;
    use crate::db::test_pool;
    use crate::domain::candidate::CandidateInput;

    const DA: i64 = 100;

    async fn setup(pool: &SqlitePool) -> i64 {
        let candidate = candidates::create(
            pool,
            &CandidateInput {
                last_name: "BENALI".into(),
                first_name: "Yacine".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        candidate.id
    }

    fn enrol(price: i64) -> EnrollmentInput {
        EnrollmentInput {
            category_code: "B".into(),
            agreed_price_centimes: price * DA,
            theory_hours_target: 30,
            practical_hours_target: 30,
            ..Default::default()
        }
    }

    async fn pay(pool: &SqlitePool, enrollment_id: i64, amount: i64) -> payments::Payment {
        payments::create(
            pool,
            enrollment_id,
            &payments::PaymentInput {
                amount_centimes: amount * DA,
                paid_on: "2026-10-18".into(),
                method_code: "cash".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
    }

    async fn log_hours(pool: &SqlitePool, enrollment_id: i64, kind: &str, minutes: i64) {
        lessons::create(
            pool,
            enrollment_id,
            &lessons::LessonInput {
                kind: kind.into(),
                occurred_on: "2026-10-18".into(),
                minutes,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn a_new_enrolment_owes_the_full_agreed_price() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.balance_centimes, 35_000 * DA);
        assert_eq!(s.paid_centimes, 0);
    }

    #[tokio::test]
    async fn changing_the_price_list_does_not_change_an_existing_enrolment() {
        // The single most damaging mistake this class of software makes.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        sqlx::query("UPDATE licence_categories SET default_price_centimes = ?1 WHERE code = 'B'")
            .bind(99_000 * DA)
            .execute(&pool)
            .await
            .unwrap();

        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.charges.agreed_price, 35_000 * DA);
        assert_eq!(s.balance_centimes, 35_000 * DA);
    }

    #[tokio::test]
    async fn instalments_reduce_the_balance() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        pay(&pool, e.id, 12_000).await;
        pay(&pool, e.id, 10_000).await;

        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.paid_centimes, 22_000 * DA);
        assert_eq!(s.balance_centimes, 13_000 * DA);
    }

    #[tokio::test]
    async fn receipt_numbers_are_sequential_and_gapless() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let a = pay(&pool, e.id, 1_000).await;
        let b = pay(&pool, e.id, 1_000).await;
        let c = pay(&pool, e.id, 1_000).await;

        assert_eq!(a.receipt_number, "0001");
        assert_eq!(b.receipt_number, "0002");
        assert_eq!(c.receipt_number, "0003");
    }

    #[tokio::test]
    async fn a_rejected_payment_does_not_burn_a_receipt_number() {
        // A gap in the sequence looks like theft to an owner.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let bad = payments::create(
            &pool,
            e.id,
            &payments::PaymentInput {
                amount_centimes: 0, // invalid
                paid_on: "2026-10-18".into(),
                method_code: "cash".into(),
                ..Default::default()
            },
        )
        .await;
        assert!(bad.is_err());

        let good = pay(&pool, e.id, 1_000).await;
        assert_eq!(good.receipt_number, "0001");
    }

    #[tokio::test]
    async fn reversing_a_payment_restores_the_balance_and_keeps_both_rows() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let p = pay(&pool, e.id, 12_000).await;
        assert_eq!(summary(&pool, e.id).await.unwrap().balance_centimes, 23_000 * DA);

        let reversal = payments::reverse(&pool, p.id, "entered twice").await.unwrap();
        assert_eq!(reversal.amount_centimes, -12_000 * DA);
        assert_eq!(reversal.reverses_payment_id, Some(p.id));

        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.paid_centimes, 0);
        assert_eq!(s.balance_centimes, 35_000 * DA);

        // The original receipt still exists and keeps its number.
        let all = payments::list_for_enrollment(&pool, e.id).await.unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(payments::get(&pool, p.id).await.unwrap().receipt_number, "0001");
    }

    #[tokio::test]
    async fn a_payment_cannot_be_reversed_twice() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let p = pay(&pool, e.id, 5_000).await;

        payments::reverse(&pool, p.id, "mistake").await.unwrap();
        assert!(payments::reverse(&pool, p.id, "again").await.is_err());
    }

    #[tokio::test]
    async fn a_reversal_cannot_itself_be_reversed() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let p = pay(&pool, e.id, 5_000).await;
        let r = payments::reverse(&pool, p.id, "mistake").await.unwrap();

        assert!(payments::reverse(&pool, r.id, "undo the undo").await.is_err());
    }

    #[tokio::test]
    async fn hours_accumulate_toward_the_right_target() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        log_hours(&pool, e.id, "theory", 120).await;
        log_hours(&pool, e.id, "maneuvers", 90).await;
        log_hours(&pool, e.id, "road", 90).await;

        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.minutes.theory, 120);
        assert_eq!(s.minutes.practical(), 180, "créneau counts as practical");
        assert_eq!(s.theory.done_minutes, 120);
        assert_eq!(s.practical.done_minutes, 180);
        assert_eq!(s.practical.remaining_minutes, 30 * 60 - 180);
    }

    #[tokio::test]
    async fn deleting_a_lesson_removes_its_hours() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        log_hours(&pool, e.id, "road", 120).await;
        let all = lessons::list_for_enrollment(&pool, e.id).await.unwrap();
        lessons::soft_delete(&pool, all[0].id).await.unwrap();

        assert_eq!(summary(&pool, e.id).await.unwrap().practical.done_minutes, 0);
    }

    #[tokio::test]
    async fn extra_hours_are_charged_once_the_allowance_is_used_up() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(
            &pool,
            candidate,
            &EnrollmentInput {
                extra_hour_price_centimes: 1_500 * DA,
                practical_hours_target: 2,
                ..enrol(35_000)
            },
        )
        .await
        .unwrap();

        log_hours(&pool, e.id, "road", 120).await; // exactly the allowance
        assert_eq!(summary(&pool, e.id).await.unwrap().charges.extra_hours, 0);

        log_hours(&pool, e.id, "road", 30).await; // half an hour over
        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.charges.extra_hours, 1_500 * DA, "charged per started hour");
        assert_eq!(s.balance_centimes, 36_500 * DA);
    }

    fn in_days(days: i64) -> String {
        (chrono::Utc::now().date_naive() + chrono::Duration::days(days))
            .format("%Y-%m-%d")
            .to_string()
    }

    async fn book(pool: &SqlitePool, enrollment_id: i64, days: i64, minutes: i64) -> lessons::Lesson {
        lessons::schedule(
            pool,
            enrollment_id,
            &lessons::ScheduleInput {
                kind: "road".into(),
                scheduled_on: in_days(days),
                scheduled_time: "09:00".into(),
                minutes,
                plan_note: "créneau puis circulation".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn a_booked_session_is_not_hours_taught() {
        // The single most important rule of the scheduling work: hours feed the
        // extra-hour charge, so counting a booking would bill a candidate for a
        // lesson they have not had.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        book(&pool, e.id, 3, 120).await;

        let s = summary(&pool, e.id).await.unwrap();
        assert_eq!(s.practical.done_minutes, 0);
        assert_eq!(s.minutes.total(), 0);
    }

    #[tokio::test]
    async fn completing_a_session_turns_it_into_hours() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let booked = book(&pool, e.id, 0, 120).await;

        lessons::complete(&pool, booked.id, &lessons::CompleteInput::default())
            .await
            .unwrap();

        assert_eq!(summary(&pool, e.id).await.unwrap().practical.done_minutes, 120);
    }

    #[tokio::test]
    async fn completing_with_blanks_uses_what_was_planned() {
        // One click for the common case: it ran as booked.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let booked = book(&pool, e.id, 0, 90).await;

        let done = lessons::complete(&pool, booked.id, &lessons::CompleteInput::default())
            .await
            .unwrap();

        assert_eq!(done.minutes, 90);
        assert_eq!(done.occurred_on, in_days(0));
        assert_eq!(done.status, "done");
    }

    #[tokio::test]
    async fn a_session_that_ran_long_records_the_real_duration() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let booked = book(&pool, e.id, 0, 60).await;

        lessons::complete(
            &pool,
            booked.id,
            &lessons::CompleteInput { minutes: 95, ..Default::default() },
        )
        .await
        .unwrap();

        assert_eq!(summary(&pool, e.id).await.unwrap().practical.done_minutes, 95);
    }

    #[tokio::test]
    async fn a_missed_session_is_kept_but_counts_as_nothing() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let booked = book(&pool, e.id, 0, 60).await;

        lessons::set_not_held(&pool, booked.id, "missed").await.unwrap();

        assert_eq!(summary(&pool, e.id).await.unwrap().practical.done_minutes, 0);
        // Still on record — a pattern of no-shows is worth seeing.
        assert_eq!(lessons::list_for_enrollment(&pool, e.id).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_completed_session_cannot_be_marked_missed_afterwards() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let booked = book(&pool, e.id, 0, 60).await;
        lessons::complete(&pool, booked.id, &lessons::CompleteInput::default())
            .await
            .unwrap();

        assert!(lessons::set_not_held(&pool, booked.id, "missed").await.is_err());
    }

    #[tokio::test]
    async fn the_next_session_is_the_soonest_one_booked() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        book(&pool, e.id, 10, 60).await;
        let soonest = book(&pool, e.id, 2, 60).await;
        book(&pool, e.id, 5, 60).await;

        let next = lessons::next_planned(&pool, e.id).await.unwrap().unwrap();
        assert_eq!(next.id, soonest.id);
    }

    #[tokio::test]
    async fn the_last_note_is_what_to_work_on_next() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let first = book(&pool, e.id, 0, 60).await;
        lessons::complete(
            &pool,
            first.id,
            &lessons::CompleteInput {
                notes: "démarrages en côte à revoir".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        assert_eq!(
            lessons::last_note(&pool, e.id).await.unwrap(),
            "démarrages en côte à revoir"
        );
    }

    #[tokio::test]
    async fn the_day_list_shows_who_is_in_and_what_for() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        book(&pool, e.id, 0, 60).await;
        book(&pool, e.id, 1, 60).await; // tomorrow, must not appear

        let today = lessons::list_for_day(&pool, &in_days(0)).await.unwrap();
        assert_eq!(today.len(), 1);
        assert_eq!(today[0].last_name, "BENALI");
        assert_eq!(today[0].kind, "road");
        assert_eq!(today[0].scheduled_time.as_deref(), Some("09:00"));
        assert_eq!(today[0].plan_note, "créneau puis circulation");
    }

    #[tokio::test]
    async fn a_session_can_be_booked_for_next_month() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        assert!(lessons::schedule(
            &pool,
            e.id,
            &lessons::ScheduleInput {
                kind: "road".into(),
                scheduled_on: in_days(30),
                minutes: 60,
                ..Default::default()
            },
        )
        .await
        .is_ok());
    }

    #[tokio::test]
    async fn a_payment_cannot_be_dated_in_the_future() {
        // A mistyped year would park the payment outside every period the
        // owner ever looks at: counted, but invisible.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let far_future = (chrono::Utc::now().date_naive() + chrono::Duration::days(400))
            .format("%Y-%m-%d")
            .to_string();

        let attempt = payments::create(
            &pool,
            e.id,
            &payments::PaymentInput {
                amount_centimes: 1_000 * DA,
                paid_on: far_future,
                method_code: "cash".into(),
                ..Default::default()
            },
        )
        .await;

        assert!(matches!(attempt, Err(AppError::Validation(code, _)) if code.contains("dateFuture")));
        // And it did not consume a receipt number.
        assert!(payments::list_for_enrollment(&pool, e.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_lesson_cannot_be_dated_in_the_future() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let tomorrow_plus = (chrono::Utc::now().date_naive() + chrono::Duration::days(5))
            .format("%Y-%m-%d")
            .to_string();

        let attempt = lessons::create(
            &pool,
            e.id,
            &lessons::LessonInput {
                kind: "road".into(),
                occurred_on: tomorrow_plus,
                minutes: 60,
                ..Default::default()
            },
        )
        .await;

        assert!(matches!(attempt, Err(AppError::Validation(code, _)) if code.contains("dateFuture")));
    }

    #[tokio::test]
    async fn a_payment_dated_today_is_still_accepted() {
        // The guard must not refuse ordinary daily use.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();

        let today = chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string();
        assert!(payments::create(
            &pool,
            e.id,
            &payments::PaymentInput {
                amount_centimes: 1_000 * DA,
                paid_on: today,
                method_code: "cash".into(),
                ..Default::default()
            },
        )
        .await
        .is_ok());
    }

    #[tokio::test]
    async fn an_enrolment_with_a_payment_cannot_be_deleted() {
        // Otherwise the balance silently leaves the receivables total and the
        // owner is never told. Withdrawing is the supported way out.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        pay(&pool, e.id, 5_000).await;

        let attempt = soft_delete(&pool, e.id).await;
        assert!(matches!(attempt, Err(AppError::Validation(code, _)) if code.contains("hasPayments")));

        // Still there, still owing.
        assert_eq!(summary(&pool, e.id).await.unwrap().balance_centimes, 30_000 * DA);
    }

    #[tokio::test]
    async fn an_enrolment_with_no_payments_can_be_deleted_and_takes_its_hours() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        log_hours(&pool, e.id, "road", 120).await;

        soft_delete(&pool, e.id).await.unwrap();

        assert!(matches!(get(&pool, e.id).await, Err(AppError::NotFound)));
        let orphaned: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM lessons WHERE enrollment_id = ?1 AND deleted_at IS NULL",
        )
        .bind(e.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(orphaned.0, 0, "hours must not outlive their enrolment");
    }

    #[tokio::test]
    async fn a_candidate_with_a_payment_cannot_be_deleted() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        pay(&pool, e.id, 1_000).await;

        let attempt = candidates::soft_delete(&pool, candidate).await;
        assert!(matches!(attempt, Err(AppError::Validation(code, _)) if code.contains("hasPayments")));
        assert!(candidates::get(&pool, candidate).await.is_ok());
    }

    #[tokio::test]
    async fn deleting_a_candidate_cascades_to_their_enrolments_and_hours() {
        // A deleted candidate must not leave live enrolments behind, or the
        // candidate screen and the receivables screen disagree about the money.
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        log_hours(&pool, e.id, "theory", 60).await;

        candidates::soft_delete(&pool, candidate).await.unwrap();

        assert!(matches!(get(&pool, e.id).await, Err(AppError::NotFound)));
        let live: (i64,) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM enrollments WHERE candidate_id = ?1 AND deleted_at IS NULL)
                  + (SELECT COUNT(*) FROM lessons WHERE enrollment_id = ?2 AND deleted_at IS NULL)",
        )
        .bind(candidate)
        .bind(e.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(live.0, 0);
    }

    #[tokio::test]
    async fn withdrawing_is_the_way_to_clear_a_debt_from_the_chase_list() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(&pool, candidate, &enrol(35_000)).await.unwrap();
        pay(&pool, e.id, 5_000).await;

        update(
            &pool,
            e.id,
            &EnrollmentInput {
                status: "withdrawn".into(),
                ..enrol(35_000)
            },
        )
        .await
        .unwrap();

        // Off the chase list, but the money and the receipt are still on record.
        assert_eq!(
            crate::db::reports::receivables(&pool).await.unwrap().enrollments_owing,
            0
        );
        assert_eq!(summary(&pool, e.id).await.unwrap().paid_centimes, 5_000 * DA);
    }

    #[tokio::test]
    async fn a_discount_reduces_the_balance() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let e = create(
            &pool,
            candidate,
            &EnrollmentInput { discount_centimes: 5_000 * DA, ..enrol(35_000) },
        )
        .await
        .unwrap();

        assert_eq!(summary(&pool, e.id).await.unwrap().balance_centimes, 30_000 * DA);
    }

    #[tokio::test]
    async fn a_discount_larger_than_the_price_is_rejected() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let bad = create(
            &pool,
            candidate,
            &EnrollmentInput { discount_centimes: 99_000 * DA, ..enrol(35_000) },
        )
        .await;
        assert!(bad.is_err());
    }

    #[tokio::test]
    async fn the_same_candidate_cannot_enrol_twice_in_one_category() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        create(&pool, candidate, &enrol(35_000)).await.unwrap();
        let second = create(&pool, candidate, &enrol(35_000)).await;
        assert!(matches!(second, Err(AppError::Duplicate(_))));
    }

    #[tokio::test]
    async fn an_unknown_category_is_rejected() {
        let pool = test_pool().await;
        let candidate = setup(&pool).await;
        let bad = create(
            &pool,
            candidate,
            &EnrollmentInput { category_code: "ZZ".into(), ..enrol(35_000) },
        )
        .await;
        assert!(bad.is_err());
    }

    #[tokio::test]
    async fn enrolment_falls_back_to_the_price_list_when_the_form_leaves_price_blank() {
        let pool = test_pool().await;
        sqlx::query("UPDATE licence_categories SET default_price_centimes = ?1, theory_hours_target = 30, practical_hours_target = 25 WHERE code = 'B'")
            .bind(40_000 * DA)
            .execute(&pool)
            .await
            .unwrap();

        let candidate = setup(&pool).await;
        let e = create(
            &pool,
            candidate,
            &EnrollmentInput { category_code: "B".into(), ..Default::default() },
        )
        .await
        .unwrap();

        assert_eq!(e.agreed_price_centimes, 40_000 * DA);
        assert_eq!(e.practical_hours_target, 25);
    }
}

/// One row of the "who is this session for?" picker.
///
/// Carries the candidate's name in both scripts so the picker can show the
/// right one without a second query per row, and the enrolment's status so a
/// candidate who has been presented or has abandoned can be told apart from
/// one still in training — both are still bookable. Someone who was ajourné
/// needs more hours before a repassage, which is exactly a session someone
/// has to book.
#[derive(Debug, Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookableEnrollment {
    pub enrollment_id: i64,
    pub candidate_id: i64,
    pub last_name: String,
    pub first_name: String,
    pub category_code: String,
    pub status: String,
    /// Normalised name and phone, so the picker can filter without a round
    /// trip per keystroke on a machine with an HDD.
    pub search_text: String,
    /// Passed all three exams. Not offered by default, but shown when
    /// somebody searches their name.
    #[sqlx(default)]
    pub finished: bool,
    /// The candidate's file is archived. Hidden the same way as `finished`:
    /// out of the list the picker opens on, found by typing the name.
    pub archived: bool,
    /// Already passed the exam this list is for (the session type being
    /// booked, or the sitting's exam). Hidden the same way as `finished`.
    #[sqlx(default)]
    pub passed: bool,
}

/// What the picker is choosing for, so it can leave out who has no use for it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookableFor {
    /// 'theory', 'maneuvers' or 'road': who already passed it is hidden.
    #[serde(default)]
    pub kind: Option<String>,
    /// An exam sitting: who is already in it is never offered again.
    #[serde(default)]
    pub exam_session_id: Option<i64>,
}

/// Every live enrolment, for picking one to book a session against.
///
/// Filtering happens here rather than in the picker so that searching for a
/// candidate means the same thing everywhere: `fold_query` already handles
/// accents, the several Arabic alef forms, tashkeel and tatweel, and a second
/// implementation in TypeScript would drift from it without anyone noticing.
pub async fn bookable(
    pool: &SqlitePool,
    query: &str,
    purpose: &BookableFor,
) -> Result<Vec<BookableEnrollment>, AppError> {
    let folded = crate::domain::text::fold_query(query);
    let pattern = format!("%{folded}%");

    let rows = sqlx::query_as::<_, BookableEnrollment>(
        "SELECT e.id AS enrollment_id, c.id AS candidate_id,
                c.last_name, c.first_name,
                e.category_code, e.status, c.search_text,
                c.archived_at IS NOT NULL AS archived
         FROM enrollments e
         JOIN candidates c ON c.id = e.candidate_id
         WHERE e.deleted_at IS NULL AND c.deleted_at IS NULL
           AND (?1 = '' OR c.search_text LIKE ?2)
         ORDER BY c.last_name COLLATE NOCASE, c.first_name COLLATE NOCASE",
    )
    .bind(&folded)
    .bind(&pattern)
    .fetch_all(pool)
    .await?;

    // Somebody who has passed all three has nothing left to train for, so
    // they are not in the list the picker opens on. Typing their name still
    // finds them, flagged: hiding is a convenience, and the app does not
    // refuse an action the owner means to take — a refresher before a licence
    // is collected is his business, not ours.
    //
    // The same goes for whoever already passed the exam being booked or sat
    // (a Code session, a Créneau sitting) and for an abandoned enrolment:
    // a list of fifty names is read by scrolling past the ones that do not
    // apply. Someone already in this sitting is the one exception that is
    // never offered, because entering him twice is never what was meant.
    let finished = super::exams::finished_enrollment_ids(pool).await?;
    let passed: std::collections::HashSet<i64> = match &purpose.kind {
        Some(kind) => sqlx::query_scalar(
            "SELECT DISTINCT enrollment_id FROM exam_results
             WHERE deleted_at IS NULL AND outcome = 'passed' AND kind = ?1",
        )
        .bind(kind)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect(),
        None => Default::default(),
    };
    let in_session: std::collections::HashSet<i64> = match purpose.exam_session_id {
        Some(id) => sqlx::query_scalar(
            "SELECT enrollment_id FROM exam_results
             WHERE deleted_at IS NULL AND session_id = ?1",
        )
        .bind(id)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect(),
        None => Default::default(),
    };
    let rows: Vec<BookableEnrollment> = rows
        .into_iter()
        .map(|mut row| {
            row.finished = finished.contains(&row.enrollment_id);
            row.passed = passed.contains(&row.enrollment_id);
            row
        })
        .filter(|row| !in_session.contains(&row.enrollment_id))
        .filter(|row| {
            let set_aside =
                row.finished || row.archived || row.passed || row.status == "withdrawn";
            !set_aside || !folded.is_empty()
        })
        .collect();

    Ok(rows)
}

/// Who the booking picker offers.
///
/// Its own module because the tests above sit in the middle of this file and
/// these need the exam tables, which none of those touch.
#[cfg(test)]
mod bookable_tests {
    use super::*;
    use crate::db::{candidates, exams, test_pool};
    use crate::domain::candidate::CandidateInput;

    async fn enrol(pool: &SqlitePool, last: &str) -> i64 {
        let candidate = candidates::create(
            pool,
            &CandidateInput {
                last_name: last.into(),
                first_name: "Test".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        create(
            pool,
            candidate.id,
            &EnrollmentInput {
                category_code: "B".into(),
                agreed_price_centimes: 35_000_00,
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .id
    }

    /// Sit an exam and pass it.
    async fn pass(pool: &SqlitePool, enrollment_id: i64, kind: &str, day: &str) {
        let session = exams::create_session(
            pool,
            &exams::ExamSessionInput {
                kind: kind.into(),
                held_on: day.into(),
                held_at: "08:00".into(),
                place: "Centre".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let entry = exams::add_to_session(pool, session.id, enrollment_id, 0)
            .await
            .unwrap();
        exams::set_outcome(pool, entry.id, "passed", "").await.unwrap();
    }

    #[tokio::test]
    async fn somebody_still_training_is_offered() {
        let pool = test_pool().await;
        enrol(&pool, "BENALI").await;

        assert_eq!(bookable(&pool, "", &BookableFor::default()).await.unwrap().len(), 1);
    }

    /// Passing one exam is not finishing. He still has two to train for.
    #[tokio::test]
    async fn passing_one_exam_does_not_remove_him() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        pass(&pool, enrollment, "theory", "2026-09-08").await;

        assert_eq!(bookable(&pool, "", &BookableFor::default()).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn passing_two_of_three_does_not_remove_him_either() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        pass(&pool, enrollment, "theory", "2026-09-08").await;
        pass(&pool, enrollment, "maneuvers", "2026-10-05").await;

        assert_eq!(bookable(&pool, "", &BookableFor::default()).await.unwrap().len(), 1);
    }

    /// All three passed: there is nothing left to book him for.
    #[tokio::test]
    async fn somebody_who_passed_everything_is_not_offered() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        pass(&pool, enrollment, "theory", "2026-09-08").await;
        pass(&pool, enrollment, "maneuvers", "2026-10-05").await;
        pass(&pool, enrollment, "road", "2026-10-20").await;

        assert!(bookable(&pool, "", &BookableFor::default()).await.unwrap().is_empty());
    }

    /// Hiding is a convenience, not a refusal: searching his name finds him,
    /// so a refresher before the licence is collected is still possible.
    #[tokio::test]
    async fn searching_still_finds_somebody_who_finished() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        pass(&pool, enrollment, "theory", "2026-09-08").await;
        pass(&pool, enrollment, "maneuvers", "2026-10-05").await;
        pass(&pool, enrollment, "road", "2026-10-20").await;

        let found = bookable(&pool, "benali", &BookableFor::default()).await.unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].finished, "the picker has to be able to say so");
    }

    /// One candidate finishing must not take the others out of the list.
    #[tokio::test]
    async fn only_the_finished_one_is_hidden() {
        let pool = test_pool().await;
        let done = enrol(&pool, "BENALI").await;
        enrol(&pool, "KADRI").await;

        pass(&pool, done, "theory", "2026-09-08").await;
        pass(&pool, done, "maneuvers", "2026-10-05").await;
        pass(&pool, done, "road", "2026-10-20").await;

        let offered = bookable(&pool, "", &BookableFor::default()).await.unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].last_name, "KADRI");
    }

    fn for_kind(kind: &str) -> BookableFor {
        BookableFor { kind: Some(kind.into()), exam_session_id: None }
    }

    /// Booking a Code session: whoever passed the Code is not offered, and
    /// still is for the Créneau. Typing his name finds him, flagged.
    #[tokio::test]
    async fn who_passed_this_exam_is_left_out_of_its_list() {
        let pool = test_pool().await;
        let passed = enrol(&pool, "BENALI").await;
        enrol(&pool, "KADRI").await;
        pass(&pool, passed, "theory", "2026-09-08").await;

        let code = bookable(&pool, "", &for_kind("theory")).await.unwrap();
        assert_eq!(code.len(), 1);
        assert_eq!(code[0].last_name, "KADRI");
        assert_eq!(bookable(&pool, "", &for_kind("maneuvers")).await.unwrap().len(), 2);

        let found = bookable(&pool, "benali", &for_kind("theory")).await.unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].passed, "the picker has to be able to say so");
    }

    /// Failed, then passed: the pass is what counts.
    #[tokio::test]
    async fn a_pass_after_a_failure_still_hides_him() {
        let pool = test_pool().await;
        let who = enrol(&pool, "BENALI").await;
        let first = exams::create_session(
            &pool,
            &exams::ExamSessionInput {
                kind: "theory".into(),
                held_on: "2026-08-01".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let entry = exams::add_to_session(&pool, first.id, who, 0).await.unwrap();
        exams::set_outcome(&pool, entry.id, "failed", "").await.unwrap();
        assert_eq!(bookable(&pool, "", &for_kind("theory")).await.unwrap().len(), 1);

        pass(&pool, who, "theory", "2026-09-08").await;
        assert!(bookable(&pool, "", &for_kind("theory")).await.unwrap().is_empty());
    }

    /// Adding to a sitting: who is already in it is not offered, even by name.
    #[tokio::test]
    async fn who_is_already_in_the_sitting_is_never_offered_again() {
        let pool = test_pool().await;
        let inside = enrol(&pool, "BENALI").await;
        enrol(&pool, "KADRI").await;
        let sitting = exams::create_session(
            &pool,
            &exams::ExamSessionInput {
                kind: "theory".into(),
                held_on: "2026-12-01".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        exams::add_to_session(&pool, sitting.id, inside, 0).await.unwrap();

        let purpose = BookableFor { kind: Some("theory".into()), exam_session_id: Some(sitting.id) };
        let offered = bookable(&pool, "", &purpose).await.unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].last_name, "KADRI");
        assert!(bookable(&pool, "benali", &purpose).await.unwrap().is_empty());
    }

    /// An abandoned enrolment is set aside like a finished one.
    #[tokio::test]
    async fn an_abandoned_candidate_is_found_only_by_name() {
        let pool = test_pool().await;
        let gone = enrol(&pool, "BENALI").await;
        enrol(&pool, "KADRI").await;
        let e = get(&pool, gone).await.unwrap();
        revise(
            &pool,
            gone,
            &EnrollmentRevision {
                enrolled_on: e.enrolled_on.clone(),
                agreed_price_centimes: e.agreed_price_centimes,
                discount_centimes: e.discount_centimes,
                discount_reason: String::new(),
                withdrawn: true,
            },
        )
        .await
        .unwrap();

        let offered = bookable(&pool, "", &BookableFor::default()).await.unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].last_name, "KADRI");
        assert_eq!(bookable(&pool, "benali", &BookableFor::default()).await.unwrap().len(), 1);
    }

    /// Failing the last one puts him back: he needs hours before a repassage,
    /// which is exactly a session somebody has to book.
    #[tokio::test]
    async fn failing_the_last_exam_keeps_him_in_the_list() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        pass(&pool, enrollment, "theory", "2026-09-08").await;
        pass(&pool, enrollment, "maneuvers", "2026-10-05").await;

        let session = exams::create_session(
            &pool,
            &exams::ExamSessionInput {
                kind: "road".into(),
                held_on: "2026-10-20".into(),
                held_at: "08:00".into(),
                place: "Centre".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let entry = exams::add_to_session(&pool, session.id, enrollment, 0)
            .await
            .unwrap();
        exams::set_outcome(&pool, entry.id, "failed", "").await.unwrap();

        assert_eq!(bookable(&pool, "", &BookableFor::default()).await.unwrap().len(), 1);
    }

    /// The candidate of an enrolment, for archiving.
    async fn candidate_of(pool: &SqlitePool, enrollment_id: i64) -> i64 {
        get(pool, enrollment_id).await.unwrap().candidate_id
    }

    #[tokio::test]
    async fn an_archived_candidate_leaves_the_list_the_board_and_the_picker() {
        let pool = test_pool().await;
        let kept = enrol(&pool, "BENALI").await;
        let archived = enrol(&pool, "KACI").await;
        let who = candidate_of(&pool, archived).await;

        candidates::set_archived(&pool, &[who], true).await.unwrap();

        let current = candidates::list(&pool, "", false, 50, 0).await.unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].id, candidate_of(&pool, kept).await);
        let in_archive = candidates::list(&pool, "", true, 50, 0).await.unwrap();
        assert_eq!(in_archive.len(), 1);
        assert_eq!(in_archive[0].id, who);
        assert!(in_archive[0].archived_at.is_some());
        assert_eq!(candidates::count_in(&pool, "", false).await.unwrap(), 1);
        assert_eq!(candidates::count_in(&pool, "kaci", true).await.unwrap(), 1);
        // Still in the books: backups compare this count.
        assert_eq!(candidates::count(&pool, "").await.unwrap(), 2);

        let board = exams::board(&pool).await.unwrap();
        assert_eq!(board.len(), 1);
        assert_eq!(board[0].enrollment_id, kept);

        let offered = bookable(&pool, "", &BookableFor::default()).await.unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].enrollment_id, kept);
        // Typing the name still finds them, flagged, as for somebody finished.
        let found = bookable(&pool, "kaci", &BookableFor::default()).await.unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].archived);
    }

    #[tokio::test]
    async fn archiving_changes_no_money() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        crate::db::payments::create(
            &pool,
            enrollment,
            &crate::db::payments::PaymentInput {
                amount_centimes: 10_000_00,
                paid_on: "2026-10-18".into(),
                method_code: "cash".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let owed_before = crate::db::reports::receivables(&pool).await.unwrap();
        let cash_before = crate::db::reports::cash_flow(&pool, "2026-10-01", "2026-10-31")
            .await
            .unwrap();

        let who = candidate_of(&pool, enrollment).await;
        candidates::set_archived(&pool, &[who], true).await.unwrap();

        // A candidate who still owes money is still owed it.
        let owed = crate::db::reports::receivables(&pool).await.unwrap();
        assert_eq!(owed.total_owed_centimes, owed_before.total_owed_centimes);
        assert_eq!(owed.total_owed_centimes, 25_000_00);
        // And last month's takings do not shrink.
        let cash = crate::db::reports::cash_flow(&pool, "2026-10-01", "2026-10-31")
            .await
            .unwrap();
        assert_eq!(cash.in_centimes, cash_before.in_centimes);
        assert_eq!(cash.in_centimes, 10_000_00);
        // The file itself still opens, payments and all.
        assert_eq!(summary(&pool, enrollment).await.unwrap().paid_centimes, 10_000_00);
    }

    #[tokio::test]
    async fn restoring_brings_a_candidate_back_and_both_are_logged() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        let who = candidate_of(&pool, enrollment).await;

        candidates::set_archived(&pool, &[who], true).await.unwrap();
        let first = candidates::get(&pool, who).await.unwrap().archived_at;
        // Archiving twice keeps the first date and logs nothing new.
        candidates::set_archived(&pool, &[who], true).await.unwrap();
        assert_eq!(candidates::get(&pool, who).await.unwrap().archived_at, first);

        candidates::set_archived(&pool, &[who], false).await.unwrap();
        assert!(candidates::get(&pool, who).await.unwrap().archived_at.is_none());
        assert_eq!(bookable(&pool, "", &BookableFor::default()).await.unwrap().len(), 1);
        assert_eq!(exams::board(&pool).await.unwrap().len(), 1);

        let actions: Vec<(String,)> = sqlx::query_as(
            "SELECT action FROM audit_log WHERE entity_type = 'candidate' AND entity_id = ?1
             AND action IN ('archive', 'unarchive') ORDER BY id",
        )
        .bind(who.to_string())
        .fetch_all(&pool)
        .await
        .unwrap();
        let actions: Vec<&str> = actions.iter().map(|(a,)| a.as_str()).collect();
        assert_eq!(actions, ["archive", "unarchive"]);
    }

    #[tokio::test]
    async fn archiving_an_unknown_candidate_changes_nothing() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        let who = candidate_of(&pool, enrollment).await;

        // One bad id in a batch: the whole batch is refused, nobody archived.
        assert!(candidates::set_archived(&pool, &[who, 9_999], true).await.is_err());
        assert!(candidates::get(&pool, who).await.unwrap().archived_at.is_none());
    }

    fn revision(price: i64, discount: i64, withdrawn: bool) -> EnrollmentRevision {
        EnrollmentRevision {
            enrolled_on: "2026-09-15".into(),
            agreed_price_centimes: price * 100,
            discount_centimes: discount * 100,
            discount_reason: "Frère inscrit".into(),
            withdrawn,
        }
    }

    #[tokio::test]
    async fn a_mistyped_price_is_corrected_and_logged() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await; // 35 000 DA

        let after = revise(&pool, enrollment, &revision(32_000, 2_000, false)).await.unwrap();
        assert_eq!(after.agreed_price_centimes, 32_000_00);
        assert_eq!(after.discount_centimes, 2_000_00);
        assert_eq!(after.enrolled_on, "2026-09-15");
        assert_eq!(after.status, "forming");
        assert_eq!(summary(&pool, enrollment).await.unwrap().balance_centimes, 30_000_00);

        let logged: (String, String) = sqlx::query_as(
            "SELECT before_json, after_json FROM audit_log
             WHERE entity_type = 'enrollment' AND action = 'revise' AND entity_id = ?1",
        )
        .bind(enrollment.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(logged.0.contains("3500000"), "before keeps the old price");
        assert!(logged.1.contains("3200000"), "after has the new one");
    }

    #[tokio::test]
    async fn a_dropout_leaves_creances_and_comes_back() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;
        crate::db::payments::create(
            &pool,
            enrollment,
            &crate::db::payments::PaymentInput {
                amount_centimes: 10_000_00,
                paid_on: "2026-10-18".into(),
                method_code: "cash".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let owed = || async { crate::db::reports::receivables(&pool).await.unwrap().total_owed_centimes };
        let cash = || async {
            crate::db::reports::cash_flow(&pool, "2026-10-01", "2026-10-31").await.unwrap().in_centimes
        };
        assert_eq!(owed().await, 25_000_00);

        let gone = revise(&pool, enrollment, &revision(35_000, 0, true)).await.unwrap();
        assert_eq!(gone.status, "withdrawn");
        assert_eq!(owed().await, 0, "nobody chases a candidate who left");
        assert_eq!(cash().await, 10_000_00, "what he paid is still in the books");

        let back = revise(&pool, enrollment, &revision(35_000, 0, false)).await.unwrap();
        assert_eq!(back.status, "forming");
        assert_eq!(owed().await, 25_000_00);
    }

    #[tokio::test]
    async fn an_impossible_revision_changes_nothing() {
        let pool = test_pool().await;
        let enrollment = enrol(&pool, "BENALI").await;

        assert!(revise(&pool, enrollment, &revision(30_000, 31_000, false)).await.is_err());
        assert!(revise(&pool, enrollment, &revision(-1, 0, false)).await.is_err());
        let mut bad_date = revision(30_000, 0, false);
        bad_date.enrolled_on = "15/09/2026".into();
        assert!(revise(&pool, enrollment, &bad_date).await.is_err());

        let unchanged = get(&pool, enrollment).await.unwrap();
        assert_eq!(unchanged.agreed_price_centimes, 35_000_00);
        let logged: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM audit_log WHERE entity_type = 'enrollment'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(logged.0, 0);
    }
}
