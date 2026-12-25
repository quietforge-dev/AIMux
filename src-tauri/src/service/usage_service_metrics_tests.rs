use super::*;
use serde_json::json;

#[tokio::test]
async fn usage_records_filter_by_partial_account_name_and_escape_like_wildcards() {
    let pool = pool().await;
    for (id, name) in [
        ("mdkj-1", "Mdkj-004"),
        ("mdkj-2", "Mdkj-004 backup"),
        ("other", "Other account"),
        ("literal-percent", "Mdkj-100%"),
    ] {
        let mut row = record(id, false, Some("2026-12-03T02:00:00Z"), true);
        row.account_name = Some(name.into());
        create(&pool, row, &Default::default()).await.unwrap();
    }

    let matches = list(
        &pool,
        0,
        20,
        Some("Mdkj-004"),
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(matches.total, 2);
    assert_eq!(matches.summary.request_count, 2);
    assert!(matches.items.iter().all(|item| item
        .record
        .account_name
        .as_deref()
        .unwrap()
        .contains("Mdkj-004")));

    let literal_percent = list(
        &pool,
        0,
        20,
        Some("100%"),
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(literal_percent.total, 1);
    assert_eq!(literal_percent.items[0].record.id, "literal-percent");
}

#[tokio::test]
async fn account_snapshots_average_saved_metrics_without_recalculating() {
    let pool = pool().await;
    let account = crate::dao::account_dao::create(&pool, serde_json::from_value(json!({
        "name":"metrics", "type":"openai", "base_url":"https://example.invalid", "api_key":"fake-test-key"
    })).unwrap()).await.unwrap();
    for (id, input, cached, rate, throughput) in
        [("a", 100, 85, 0.1, 7.0), ("b", 900, 90, 0.5, 17.0)]
    {
        let mut row = record(id, false, Some("2026-11-30T02:00:00Z"), true);
        row.account_id = Some(account.id.clone());
        row.input_tokens = Some(input);
        row.cached_tokens = Some(cached);
        create(&pool, row, &Default::default()).await.unwrap();
        // Make stored metrics deliberately different to catch any read-time recalculation.
        sqlx::query("UPDATE usage_records SET cache_rate=?,throughput=? WHERE id=?")
            .bind(rate)
            .bind(throughput)
            .bind(id)
            .execute(pool.raw())
            .await
            .unwrap();
    }
    crate::dao::account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    let saved = crate::dao::account_dao::get(&pool, &account.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.recent_200_avg_throughput, Some(12.0));
    assert!((saved.recent_200_avg_cache_rate.unwrap() - 0.3).abs() < 1e-12);
    assert_eq!(saved.recent_200_request_count, 2);
}

#[tokio::test]
async fn usage_list_reports_current_account_enabled_state_for_disable_action() {
    let pool = pool().await;
    let account = crate::dao::account_dao::create(
        &pool,
        serde_json::from_value(json!({
            "name":"status-account", "type":"openai", "base_url":"https://example.invalid", "api_key":"fake-status-key"
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let mut usage = record("status-row", true, Some("2026-11-30T02:00:00Z"), true);
    usage.account_id = Some(account.id.clone());
    usage.account_name = Some(account.name.clone());
    create(&pool, usage, &Default::default()).await.unwrap();

    let enabled = list(&pool, 0, 20, None, None, None, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(enabled.items[0].account_active, Some(true));

    crate::dao::account_dao::set_status(&pool, &account.id, "disabled", None)
        .await
        .unwrap();
    let disabled = list(&pool, 0, 20, None, None, None, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(disabled.items[0].account_active, Some(false));

    crate::dao::account_dao::set_status(&pool, &account.id, "disabled", Some(1))
        .await
        .unwrap();
    sqlx::query("UPDATE accounts SET disabled_until=? WHERE user_id=? AND id=?")
        .bind(crate::utils::time::unix_now_millis() - 1)
        .bind(pool.user_id())
        .bind(&account.id)
        .execute(pool.raw())
        .await
        .unwrap();
    let expired = list(&pool, 0, 20, None, None, None, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(expired.items[0].account_active, Some(true));
}

async fn pool() -> UserDb {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    UserDb::new(pool, "local")
}

fn record(id: &str, stream: bool, ended: Option<&str>, success: bool) -> UsageRecord {
    serde_json::from_value(json!({
        "id":id, "trace_id":id, "started_at":"2026-11-30T01:00:00Z", "ended_at":ended,
        "stream":stream, "success":success, "attempts":1,
        "input_tokens":100, "cached_tokens":85, "output_tokens":100,
        "duration_ms":4000, "first_token_ms":2000,
        "cache_rate":0.1, "throughput":999
    }))
    .unwrap()
}

#[tokio::test]
async fn persists_nonstream_stream_failures_and_reads_metrics_without_recalculating() {
    let pool = pool().await;
    let end = "2026-11-30T02:00:00Z";
    create(
        &pool,
        record("nonstream", false, Some(end), true),
        &Default::default(),
    )
    .await
    .unwrap();
    let saved = detail(&pool, "nonstream").await.unwrap().unwrap();
    assert_eq!(
        (saved.cache_rate, saved.throughput),
        (Some(0.85), Some(25.0))
    );
    create(
        &pool,
        record("stream", true, None, false),
        &Default::default(),
    )
    .await
    .unwrap();
    let pending = detail(&pool, "stream").await.unwrap().unwrap();
    assert_eq!((pending.cache_rate, pending.throughput), (None, None));
    finish_stream(
        &pool,
        "stream",
        end,
        4000,
        Some(2000),
        true,
        Some(200),
        None,
        None,
        (Some(100), Some(100), Some(200), Some(85)),
        &Default::default(),
    )
    .await
    .unwrap();
    let saved = detail(&pool, "stream").await.unwrap().unwrap();
    assert_eq!(
        (saved.cache_rate, saved.throughput),
        (Some(0.85), Some(50.0))
    );
    finish_stream(
        &pool,
        "stream",
        end,
        4000,
        Some(2000),
        false,
        Some(200),
        Some("stream_read_error"),
        None,
        (Some(100), Some(100), Some(200), Some(85)),
        &Default::default(),
    )
    .await
    .unwrap();
    let saved = detail(&pool, "stream").await.unwrap().unwrap();
    assert_eq!((saved.cache_rate, saved.throughput), (Some(0.85), None));
    // Stored values are authoritative even when they differ from raw-token formulas.
    sqlx::query("UPDATE usage_records SET cache_rate=0.12,throughput=7 WHERE id='nonstream'")
        .execute(pool.raw())
        .await
        .unwrap();
    let saved = detail(&pool, "nonstream").await.unwrap().unwrap();
    assert_eq!(
        (saved.cache_rate, saved.throughput),
        (Some(0.12), Some(7.0))
    );
    let response = list(&pool, 0, 20, None, None, None, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(
        response
            .items
            .iter()
            .find(|r| r.record.id == "nonstream")
            .unwrap()
            .record
            .throughput,
        Some(7.0)
    );
}

#[tokio::test]
async fn restart_failure_clears_metrics_and_missing_stream_cannot_be_finished() {
    let pool = pool().await;
    create(
        &pool,
        record("pending", true, None, true),
        &Default::default(),
    )
    .await
    .unwrap();
    assert_eq!(
        usage_dao::fail_unfinished_streams(&pool, "2026-11-30T02:00:00Z")
            .await
            .unwrap(),
        1
    );
    let saved = detail(&pool, "pending").await.unwrap().unwrap();
    assert!(!saved.success);
    assert_eq!((saved.cache_rate, saved.throughput), (None, None));
    assert!(finish_stream(
        &pool,
        "missing",
        "2026-11-30T02:00:00Z",
        1000,
        None,
        true,
        Some(200),
        None,
        None,
        (None, None, None, None),
        &Default::default()
    )
    .await
    .is_err());
}
