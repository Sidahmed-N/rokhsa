//! Migration 0013 on a school's existing data: someone deleted while entered
//! for an exam, and someone who abandoned before the column existed.

use sqlx::sqlite::SqlitePoolOptions;

#[tokio::test]
async fn old_data_is_cleaned_and_dated_without_touching_anyone_else() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let mut all: Vec<_> = std::fs::read_dir("migrations")
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
        .collect();
    all.sort();
    for file in all.iter().filter(|p| !p.to_string_lossy().contains("0013_")) {
        let sql = std::fs::read_to_string(file).unwrap();
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    }

    let at = "2026-10-01T08:00:00+00:00";
    sqlx::raw_sql(&format!(
        "INSERT INTO candidates (id, last_name, first_name, registered_at, created_at, updated_at, deleted_at) VALUES
            (1, 'Supprime', '', '{at}', '{at}', '{at}', '{at}'),
            (2, 'Abandon',  '', '{at}', '{at}', '{at}', NULL),
            (3, 'Normal',   '', '{at}', '{at}', '{at}', NULL);
         INSERT INTO enrollments (id, candidate_id, category_code, enrolled_on, status, created_at, updated_at, deleted_at) VALUES
            (1, 1, 'B', '2026-10-01', 'forming',   '{at}', '{at}', '{at}'),
            (2, 2, 'B', '2026-10-01', 'withdrawn', '{at}', '2026-12-01T00:00:00+00:00', NULL),
            (3, 3, 'B', '2026-10-01', 'forming',   '{at}', '{at}', NULL);
         INSERT INTO exam_results (id, enrollment_id, kind, sat_on, created_at, updated_at) VALUES
            (1, 1, 'theory', '2026-12-01', '{at}', '{at}'),
            (3, 3, 'theory', '2026-12-01', '{at}', '{at}');
         INSERT INTO exam_fee_charges (enrollment_id, result_id, kind, amount_centimes, charged_on, created_at) VALUES
            (1, 1, 'theory', 200000, '2026-12-01', '{at}'),
            (3, 3, 'theory', 200000, '2026-12-01', '{at}');
         INSERT INTO audit_log (at, entity_type, entity_id, action, before_json, after_json) VALUES
            ('2026-11-05T09:00:00+00:00', 'enrollment', '2', 'revise', '{{\"status\":\"forming\"}}', '{{\"status\":\"withdrawn\"}}'),
            ('2026-12-01T00:00:00+00:00', 'enrollment', '2', 'revise', '{{\"status\":\"withdrawn\"}}', '{{\"status\":\"withdrawn\"}}');"
    ))
    .execute(&pool)
    .await
    .unwrap();

    let new = all.iter().find(|p| p.to_string_lossy().contains("0013_")).unwrap();
    sqlx::raw_sql(&std::fs::read_to_string(new).unwrap()).execute(&pool).await.unwrap();

    for table in ["exam_results", "exam_fee_charges"] {
        let live: Vec<(i64,)> =
            sqlx::query_as(&format!("SELECT enrollment_id FROM {table} WHERE deleted_at IS NULL"))
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(live, vec![(3,)], "{table}");
    }
    let dates: Vec<(i64, Option<String>)> =
        sqlx::query_as("SELECT id, withdrawn_at FROM enrollments ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(dates[1].1.as_deref(), Some("2026-11-05T09:00:00+00:00"));
    assert_eq!((&dates[0].1, &dates[2].1), (&None, &None));
}
