use super::*;
use crate::database::UserDb;
use crate::{
    dao::{account_dao, account_metrics_dao},
    model::account::Account,
};
use serde_json::json;
use sqlx::sqlite::SqlitePoolOptions;
use std::time::Duration;

async fn pool() -> UserDb {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    UserDb::new(pool, "local")
}

async fn account(pool: &UserDb) -> Account {
    account_dao::create(
        pool,
        serde_json::from_value(json!({
            "name":"metrics", "type":"openai", "base_url":"https://example.invalid",
            "api_key":"fake-key", "priority":7, "multiplier":0.2
        }))
        .unwrap(),
    )
    .await
    .unwrap()
}

async fn row(pool: &UserDb, account: &str, id: &str, success: bool) {
    sqlx::query("INSERT INTO usage_records(user_id,id,trace_id,account_id,started_at,ended_at,stream,success,attempts,duration_ms,first_token_ms,cache_rate,throughput) VALUES(?,?,?,?,'2026-11-30T01:00:00Z','2026-11-30T02:00:00Z',1,?,1,3000,1000,0,10)")
        .bind(pool.user_id()).bind(id).bind(id).bind(account).bind(success).execute(pool.raw()).await.unwrap();
}

async fn saved(pool: &UserDb, id: &str) -> Account {
    account_dao::get(pool, id).await.unwrap().unwrap()
}

#[tokio::test]
async fn common_window_excludes_pending_and_does_not_search_back_for_valid_samples() {
    let pool = pool().await;
    let account = account(&pool).await;
    // 201 completed attempts, ordered deterministically by ID when timestamps tie.
    for i in 0..201 {
        row(&pool, &account.id, &format!("{i:04}"), i % 2 == 0).await;
    }
    sqlx::query("UPDATE usage_records SET throughput=9999 WHERE id='0000'")
        .execute(pool.raw())
        .await
        .unwrap();
    row(&pool, &account.id, "pending", true).await;
    sqlx::query("UPDATE usage_records SET ended_at=NULL WHERE id='pending'")
        .execute(pool.raw())
        .await
        .unwrap();
    account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    let actual = saved(&pool, &account.id).await;
    assert_eq!(actual.recent_200_request_count, 200);
    assert_eq!(actual.recent_200_success_rate, Some(0.5));
    assert_eq!(actual.recent_200_avg_throughput, Some(10.0));
    assert_eq!(actual.recent_200_avg_cache_rate, Some(0.0));
    assert_eq!(actual.recent_200_avg_first_token_ms, Some(1000.0));
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "EXPLAIN QUERY PLAN SELECT id FROM usage_records WHERE account_id=? AND ended_at IS NOT NULL AND ended_at<>'' ORDER BY started_at DESC,id DESC LIMIT 200"
    ).bind(&account.id).fetch_all(pool.raw()).await.unwrap();
    assert!(plan
        .iter()
        .any(|row| row.3.contains("idx_usage_account_recent_completed")));
}

#[tokio::test]
async fn averages_stored_values_zero_cache_and_valid_successful_samples_only() {
    let pool = pool().await;
    let account = account(&pool).await;
    for (id, success) in [("a", true), ("b", true), ("c", false), ("d", true)] {
        row(&pool, &account.id, id, success).await;
    }
    // Non-stream TTFT must never be used, even if a legacy row happens to have a value.
    sqlx::query("UPDATE usage_records SET stream=0,first_token_ms=9000,duration_ms=5000,cache_rate=1,throughput=30 WHERE id='b'").execute(pool.raw()).await.unwrap();
    sqlx::query("UPDATE usage_records SET first_token_ms=900000,duration_ms=900000,cache_rate=1,throughput=900000 WHERE id='c'").execute(pool.raw()).await.unwrap();
    sqlx::query("UPDATE usage_records SET first_token_ms=-1,duration_ms=-1,cache_rate=NULL,throughput=NULL WHERE id='d'").execute(pool.raw()).await.unwrap();
    account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    let actual = saved(&pool, &account.id).await;
    assert_eq!(actual.recent_200_request_count, 4);
    assert_eq!(actual.recent_200_success_rate, Some(0.75));
    assert_eq!(actual.recent_200_avg_first_token_ms, Some(1000.0));
    assert_eq!(actual.recent_200_avg_duration_ms, Some(4000.0));
    assert_eq!(actual.recent_200_avg_cache_rate, Some(0.5));
    assert_eq!(actual.recent_200_avg_throughput, Some(20.0));
    // Aggregation is a snapshot only: no config, score, monitor or timestamps are changed.
    assert_eq!(actual.priority, account.priority);
    assert_eq!(actual.multiplier, account.multiplier);
    assert_eq!(actual.updated_at, account.updated_at);
    assert_eq!(
        actual.monitor_average_duration_ms,
        account.monitor_average_duration_ms
    );
    let statistics = crate::service::statistics_service::tokens(&pool)
        .await
        .unwrap();
    let stats = &statistics["accounts_today"][0];
    assert_eq!(stats["recent_200_avg_cache_rate"], 0.5);
    assert!(stats.get("recent_cache_rate").is_none());
    let view = serde_json::to_value(account_dao::to_view(actual)).unwrap();
    assert_eq!(view["recent_200_avg_throughput"], 20.0);
}

#[tokio::test]
async fn empty_failed_invalid_samples_and_deleted_accounts_are_safe() {
    let pool = pool().await;
    let account = account(&pool).await;
    account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    let empty = saved(&pool, &account.id).await;
    assert_eq!(empty.recent_200_request_count, 0);
    assert_eq!(empty.recent_200_success_rate, None);
    row(&pool, &account.id, "failed", false).await;
    account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    let failed = saved(&pool, &account.id).await;
    assert_eq!(failed.recent_200_success_rate, Some(0.0));
    assert_eq!(failed.recent_200_avg_duration_ms, None);
    assert_eq!(failed.recent_200_avg_first_token_ms, None);
    assert_eq!(failed.recent_200_avg_cache_rate, None);
    assert_eq!(failed.recent_200_avg_throughput, None);
    sqlx::query(
        "UPDATE usage_records SET success=1,first_token_ms=4000,cache_rate=2,throughput=1e999",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    let invalid = saved(&pool, &account.id).await;
    assert_eq!(invalid.recent_200_avg_first_token_ms, None);
    assert_eq!(invalid.recent_200_avg_cache_rate, None);
    assert_eq!(invalid.recent_200_avg_throughput, None);
    sqlx::query("DELETE FROM usage_records")
        .execute(pool.raw())
        .await
        .unwrap();
    account_metrics_dao::refresh(&pool, &account.id)
        .await
        .unwrap();
    assert_eq!(
        saved(&pool, &account.id).await.recent_200_success_rate,
        None
    );
    account_metrics_dao::refresh(&pool, "deleted-account")
        .await
        .unwrap();
}

#[tokio::test]
async fn queue_coalesces_and_keeps_notifications_arriving_during_computation() {
    let updater = AccountMetricsUpdater::default();
    updater.request("a").await;
    updater.request("a").await;
    assert_eq!(updater.next_batch().await, vec!["a"]);
    // First batch is in flight; this completion must schedule a second computation.
    updater.request("a").await;
    assert_eq!(updater.next_batch().await, vec!["a"]);
    let waiting = tokio::spawn({
        let updater = updater.clone();
        async move { updater.next_batch().await }
    });
    tokio::task::yield_now().await;
    updater.request("b").await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), waiting)
            .await
            .unwrap()
            .unwrap(),
        vec!["b"]
    );
}

async fn wait_count(pool: &UserDb, id: &str, count: i64) -> Account {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let row = saved(pool, id).await;
            if row.recent_200_request_count == count {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn worker_calibrates_startup_and_usage_completion_notifies_only_final_records() {
    let pool = pool().await;
    let account = account(&pool).await;
    row(&pool, &account.id, "history", true).await;
    let updater = AccountMetricsUpdater::default();
    let task = tokio::spawn(crate::background::account_metrics_task::run(
        pool.clone(),
        updater.clone(),
    ));
    wait_count(&pool, &account.id, 1).await;
    let record = serde_json::from_value(json!({
        "id":"pending", "trace_id":"pending", "account_id":account.id,
        "started_at":"2026-11-30T03:00:00Z", "stream":true,"success":false,"attempts":1
    }))
    .unwrap();
    crate::service::usage_service::create(&pool, record, &updater)
        .await
        .unwrap();
    assert_eq!(saved(&pool, &account.id).await.recent_200_request_count, 1);
    crate::service::usage_service::finish_stream(
        &pool,
        "pending",
        "2026-11-30T04:00:00Z",
        5000,
        Some(2000),
        false,
        Some(200),
        Some("client_disconnected"),
        None,
        (None, None, None, None),
        &updater,
    )
    .await
    .unwrap();
    let row = wait_count(&pool, &account.id, 2).await;
    assert_eq!(row.recent_200_success_rate, Some(0.5));
    task.abort();
    // A stopped runtime can lose queued work; a new worker always recalibrates from the DB.
    sqlx::query("UPDATE accounts SET recent_200_success_rate=1,recent_200_request_count=0")
        .execute(pool.raw())
        .await
        .unwrap();
    let next = tokio::spawn(crate::background::account_metrics_task::run(
        pool.clone(),
        Default::default(),
    ));
    assert_eq!(
        wait_count(&pool, &account.id, 2)
            .await
            .recent_200_success_rate,
        Some(0.5)
    );
    next.abort();
}

#[tokio::test]
async fn migration_backfill_matches_runtime_and_survives_wal_reopen() {
    let path =
        std::env::temp_dir().join(format!("aimux-account-metrics-{}.db", uuid::Uuid::new_v4()));
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options.clone())
        .await
        .unwrap();
    let all = sqlx::migrate!("./migrations");
    let previous = sqlx::migrate::Migrator {
        migrations: all
            .iter()
            .filter(|m| m.version < 17)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    previous.run(&pool).await.unwrap();
    let pool = UserDb::new(pool, "local");
    sqlx::query("INSERT INTO accounts(user_id,id,name,type,base_url,api_key_encrypted,status,priority,multiplier,total_requests,total_tokens,created_at,updated_at) VALUES('local','history','history','openai','https://example.invalid','','active',7,0.2,0,0,'old','old')").execute(pool.raw()).await.unwrap();
    row(&pool, "history", "one", true).await;
    row(&pool, "history", "two", false).await;
    all.run(pool.raw()).await.unwrap();
    let migrated = serde_json::to_value(saved(&pool, "history").await).unwrap();
    account_metrics_dao::refresh(&pool, "history")
        .await
        .unwrap();
    assert_eq!(
        migrated,
        serde_json::to_value(saved(&pool, "history").await).unwrap()
    );
    assert_eq!(migrated["recent_200_success_rate"], 0.5);
    pool.close().await;
    let reopened = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    all.run(&reopened).await.unwrap();
    let reopened = UserDb::new(reopened, "local");
    assert_eq!(
        saved(&reopened, "history").await.recent_200_request_count,
        2
    );
    reopened.close().await;
    tokio::fs::remove_file(path).await.unwrap();
}

#[tokio::test]
async fn cleanup_notifies_worker_and_clears_snapshots_with_no_retained_samples() {
    let pool = pool().await;
    let account = account(&pool).await;
    row(&pool, &account.id, "old", true).await;
    let old =
        crate::utils::time::utc_datetime_string(chrono::Utc::now() - chrono::Duration::days(10));
    sqlx::query("UPDATE usage_records SET started_at=?,ended_at=?")
        .bind(&old)
        .bind(&old)
        .execute(pool.raw())
        .await
        .unwrap();
    let updater = AccountMetricsUpdater::default();
    let task = tokio::spawn(crate::background::account_metrics_task::run(
        pool.clone(),
        updater.clone(),
    ));
    wait_count(&pool, &account.id, 1).await;
    assert_eq!(
        crate::service::usage_service::cleanup(&pool, 7, &updater)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        wait_count(&pool, &account.id, 0)
            .await
            .recent_200_success_rate,
        None
    );
    task.abort();
}

#[tokio::test]
async fn aggregation_write_failure_does_not_fail_usage_write_and_is_retried() {
    let pool = pool().await;
    let account = account(&pool).await;
    sqlx::raw_sql("CREATE TRIGGER reject_metrics BEFORE UPDATE OF recent_200_request_count ON accounts BEGIN SELECT RAISE(ABORT,'fixture metrics write failure'); END;")
        .execute(pool.raw()).await.unwrap();
    let updater = AccountMetricsUpdater::default();
    let record = serde_json::from_value(json!({
        "id":"final", "trace_id":"final", "account_id":account.id,
        "started_at":"2026-11-30T03:00:00Z", "ended_at":"2026-11-30T04:00:00Z",
        "stream":false,"success":true,"attempts":1,"duration_ms":1000,
        "input_tokens":100,"cached_tokens":0,"output_tokens":10
    }))
    .unwrap();
    // No worker is required for the gateway to finish saving its record.
    crate::service::usage_service::create(&pool, record, &updater)
        .await
        .unwrap();
    assert!(account_metrics_dao::refresh(&pool, &account.id)
        .await
        .is_err());
    let task = tokio::spawn(crate::background::account_metrics_task::run(
        pool.clone(),
        updater,
    ));
    tokio::time::sleep(Duration::from_millis(50)).await;
    sqlx::query("DROP TRIGGER reject_metrics")
        .execute(pool.raw())
        .await
        .unwrap();
    let row = wait_count(&pool, &account.id, 1).await;
    assert_eq!(row.recent_200_avg_cache_rate, Some(0.0));
    assert_eq!(row.recent_200_avg_throughput, Some(10.0));
    task.abort();
}
