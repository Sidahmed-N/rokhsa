//! SQLite connection and migrations.

use std::path::Path;
use std::time::Duration;

use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};
use sqlx::SqlitePool;

use crate::error::AppError;

pub mod candidates;
pub mod enrollments;
pub mod exams;
pub mod expenses;
pub mod fees;
pub mod health;
pub mod lessons;
pub mod payments;
pub mod registration;
pub mod reports;
pub mod school;

/// Open (creating if needed) the school's database and bring it up to date.
///
/// Pragma choices matter more than usual here, because these machines lose
/// power mid-operation:
///
/// * `journal_mode = WAL` — readers don't block the writer, so a report can run
///   while a payment is being saved.
/// * `synchronous = FULL` — durability over throughput. A lost receipt is far
///   worse than a slow one, and the write volume of one driving school is
///   trivial for any disk.
/// * `foreign_keys = ON` — SQLite leaves this OFF by default, which is a
///   classic source of silent orphan rows.
/// * `busy_timeout` — wait rather than fail if something else holds the lock.
pub async fn connect(path: &Path) -> Result<SqlitePool, AppError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::Internal(format!("cannot create data directory: {e}")))?;
    }

    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .acquire_timeout(Duration::from_secs(15))
        .connect_with(options)
        .await?;

    // Migrations are embedded in the binary at compile time, so a school's
    // install needs no migration files on disk.
    sqlx::migrate!("./migrations").run(&pool).await?;

    Ok(pool)
}

/// Start a transaction that will write. Every multi-row save uses this.
///
/// It takes the write lock at once, so a second save waits its turn. A plain
/// `begin` that reads first and then writes is refused on the spot when
/// another save got in between: `busy_timeout` does not apply there, and the
/// school read "Erreur de base de données" for two clicks in the same instant.
pub(crate) async fn begin_write(
    pool: &SqlitePool,
) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, AppError> {
    Ok(pool.begin_with("BEGIN IMMEDIATE").await?)
}

/// Integrity check, surfaced later in a health/diagnostics screen.
///
/// The sale is one-time, so every support call costs more than it earns — the
/// owner needs to be able to answer "is my data OK?" without phoning anyone.
pub async fn integrity_check(pool: &SqlitePool) -> Result<String, AppError> {
    let result: (String,) = sqlx::query_as("PRAGMA integrity_check")
        .fetch_one(pool)
        .await?;
    Ok(result.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two clicks at once: one reversal, one clear refusal, never a database error.
    #[tokio::test]
    async fn saves_at_the_same_instant_wait_their_turn() {
        use crate::db::{enrollments, payments, registration};

        // A real file: one in-memory connection could never collide.
        let dir = std::env::temp_dir().join(format!("rk-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pool = connect(&dir.join("t.db")).await.unwrap();
        let candidate = registration::register(
            &pool,
            &serde_json::from_value(serde_json::json!({
                "candidate": { "lastName": "BENALI", "firstName": "Karim" },
                "enrollment": { "categoryCode": "B", "enrolledOn": "2026-09-01",
                                "agreedPriceCentimes": 3_500_000 },
                "firstPaymentCentimes": 0
            }))
            .unwrap(),
        )
        .await
        .unwrap();
        let e = enrollments::list_for_candidate(&pool, candidate.id).await.unwrap()[0].id;

        for _ in 0..15 {
            let input = payments::PaymentInput {
                amount_centimes: 100_000,
                paid_on: "2026-09-05".into(),
                method_code: "cash".into(),
                ..Default::default()
            };
            let (a, b) = tokio::join!(
                payments::create(&pool, e, &input),
                payments::create(&pool, e, &input),
            );
            let (paid, _) = (a.unwrap(), b.unwrap());
            let (x, y) = tokio::join!(
                payments::reverse(&pool, paid.id, ""),
                payments::reverse(&pool, paid.id, ""),
            );
            assert_eq!(x.is_ok() as u8 + y.is_ok() as u8, 1);
            let refused = x.err().or(y.err()).unwrap();
            assert!(matches!(refused, AppError::Validation(..)), "{refused:?}");
        }
        assert_eq!(payments::total_for_enrollment(&pool, e).await.unwrap(), 1_500_000);
    }
}

#[cfg(test)]
pub(crate) async fn test_pool() -> SqlitePool {
    let options = SqliteConnectOptions::new()
        .in_memory(true)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("in-memory database");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations apply cleanly");
    pool
}
