use super::*;
use sqlx::sqlite::SqlitePoolOptions;

const END: &str = "2026-11-30T02:00:00Z";

#[tokio::test]
async fn upgrades_legacy_database_copy_and_preserves_metrics_after_reopen() {
    let folder = std::env::temp_dir().join(format!("aimux-metrics-test-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir(&folder).await.unwrap();
    let path = folder.join("legacy-copy.db");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../../migrations/0001_baseline.sql"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO usage_records(id,trace_id,started_at,ended_at,stream,success,attempts,input_tokens,cached_tokens,output_tokens,duration_ms,first_token_ms,total_tokens) VALUES('legacy','trace','2026-11-30T01:00:00Z',?,1,1,1,100,85,100,4000,2000,200)")
        .bind(END).execute(&pool).await.unwrap();
    pool.close().await;
    for _ in 0..2 {
        let upgraded = crate::database::connect(&path).await.unwrap();
        let row: (Option<f64>, Option<f64>, i64, i64) = sqlx::query_as("SELECT cache_rate,throughput,input_tokens,total_tokens FROM usage_records WHERE id='legacy'").fetch_one(&upgraded).await.unwrap();
        assert_eq!(row, (Some(0.85), Some(50.0), 100, 200));
        let applied: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM _sqlx_migrations WHERE version=15 AND success=1",
        )
        .fetch_one(&upgraded)
        .await
        .unwrap();
        assert_eq!(applied, 1);
        upgraded.close().await;
    }
    tokio::fs::remove_dir_all(folder).await.unwrap();
}

#[test]
fn metrics_preserve_precision_and_validate_completion_usage_and_duration() {
    let calculate = |success, stream, input, cached, output, duration, first| {
        UsageMetrics::calculate(
            Some(END),
            success,
            stream,
            input,
            cached,
            output,
            duration,
            first,
        )
    };
    let valid = calculate(
        true,
        true,
        Some(3),
        Some(1),
        Some(100),
        Some(4000),
        Some(2000),
    );
    assert_eq!(valid.cache_rate, Some(1.0 / 3.0));
    assert_eq!(valid.throughput, Some(50.0));
    for (stream, first) in [
        (false, Some(2000)),
        (true, None),
        (true, Some(4000)),
        (true, Some(5000)),
        (true, Some(-1)),
    ] {
        assert_eq!(
            calculate(
                true,
                stream,
                Some(100),
                Some(0),
                Some(100),
                Some(4000),
                first
            )
            .throughput,
            Some(25.0)
        );
    }
    assert_eq!(
        calculate(
            false,
            true,
            Some(100),
            Some(85),
            Some(100),
            Some(4000),
            Some(2000)
        ),
        UsageMetrics {
            cache_rate: Some(0.85),
            throughput: None
        }
    );
    for (input, cached) in [
        (None, Some(1)),
        (Some(0), Some(0)),
        (Some(-1), Some(0)),
        (Some(100), None),
        (Some(100), Some(-1)),
        (Some(100), Some(101)),
    ] {
        assert_eq!(
            calculate(true, true, input, cached, Some(100), Some(4000), Some(2000)).cache_rate,
            None
        );
    }
    for (output, duration) in [
        (None, Some(4000)),
        (Some(0), Some(4000)),
        (Some(-1), Some(4000)),
        (Some(100), None),
        (Some(100), Some(0)),
        (Some(100), Some(-1)),
    ] {
        assert_eq!(
            calculate(true, true, Some(100), Some(0), output, duration, Some(2000)).throughput,
            None
        );
    }
    for ended in [None, Some("")] {
        assert_eq!(
            UsageMetrics::calculate(
                ended,
                true,
                true,
                Some(100),
                Some(85),
                Some(100),
                Some(4000),
                Some(2000)
            ),
            UsageMetrics {
                cache_rate: None,
                throughput: None
            }
        );
    }
}

#[tokio::test]
async fn migration_backfill_matches_finalization_and_preserves_all_raw_values() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../../migrations/0001_baseline.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let mut expected = Vec::new();
    for ended in [None, Some(""), Some(END)] {
        for success in [false, true] {
            for stream in [false, true] {
                for (input, cached) in [
                    (Some(3), Some(1)),
                    (Some(100), Some(0)),
                    (Some(0), Some(0)),
                    (Some(100), None),
                    (None, Some(0)),
                    (Some(100), Some(-1)),
                    (Some(100), Some(101)),
                ] {
                    for (output, duration, first) in [
                        (Some(100), Some(4000), Some(2000)),
                        (Some(100), Some(4000), None),
                        (Some(100), Some(4000), Some(4000)),
                        (Some(100), Some(4000), Some(5000)),
                        (Some(100), Some(4000), Some(-1)),
                        (Some(0), Some(4000), None),
                        (None, Some(4000), None),
                        (Some(100), Some(0), None),
                        (Some(100), None, None),
                    ] {
                        let id = expected.len().to_string();
                        sqlx::query("INSERT INTO usage_records(id,trace_id,started_at,ended_at,stream,success,attempts,input_tokens,cached_tokens,output_tokens,duration_ms,first_token_ms) VALUES(?,?,'2026-11-30T01:00:00Z',?,?,?,1,?,?,?,?,?)")
                            .bind(&id).bind(&id).bind(ended).bind(stream).bind(success).bind(input).bind(cached).bind(output).bind(duration).bind(first).execute(&pool).await.unwrap();
                        expected.push((
                            id,
                            UsageMetrics::calculate(
                                ended, success, stream, input, cached, output, duration, first,
                            ),
                        ));
                    }
                }
            }
        }
    }
    let raw_before: Vec<(String, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>)> = sqlx::query_as("SELECT id,input_tokens,cached_tokens,output_tokens,duration_ms,first_token_ms FROM usage_records ORDER BY id").fetch_all(&pool).await.unwrap();
    sqlx::raw_sql(include_str!(
        "../../migrations/0015_usage_record_metrics.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    let raw_after = sqlx::query_as::<_, (String, Option<i64>, Option<i64>, Option<i64>, Option<i64>, Option<i64>)>("SELECT id,input_tokens,cached_tokens,output_tokens,duration_ms,first_token_ms FROM usage_records ORDER BY id").fetch_all(&pool).await.unwrap();
    assert_eq!(raw_before, raw_after);
    for (id, expected) in expected {
        let actual: (Option<f64>, Option<f64>) =
            sqlx::query_as("SELECT cache_rate,throughput FROM usage_records WHERE id=?")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(actual, (expected.cache_rate, expected.throughput));
    }
}
