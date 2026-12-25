use super::account_metrics_service::AccountMetricsUpdater;
use super::usage_metrics_service::UsageMetrics;
use crate::database::UserDb;
use crate::{
    dao::usage_dao,
    error::AppError,
    model::usage_record::UsageRecord,
    schema::usage_schema::{UsageListItem, UsageResponse, UsageSummary},
    utils::time::utc_days_ago_string,
};

/// Every new record (including non-stream responses and stream fallback writes)
/// goes through the same finalization rules before persistence.
pub async fn create(
    pool: &UserDb,
    mut record: UsageRecord,
    updater: &AccountMetricsUpdater,
) -> Result<UsageMetrics, AppError> {
    let metrics = UsageMetrics::calculate(
        record.ended_at.as_deref(),
        record.success,
        record.stream,
        record.input_tokens,
        record.cached_tokens,
        record.output_tokens,
        record.duration_ms,
        record.first_token_ms,
    );
    record.cache_rate = metrics.cache_rate;
    record.throughput = metrics.throughput;
    usage_dao::create(pool, &record).await?;
    if record.ended_at.as_deref().is_some_and(|v| !v.is_empty()) {
        if let Some(account_id) = record.account_id.as_deref() {
            updater.request(account_id).await;
        }
    }
    Ok(metrics)
}

pub async fn cache_rate_distribution(
    pool: &UserDb,
    account_id: &str,
    days: Option<i64>,
) -> Result<[i64; 4], AppError> {
    usage_dao::cache_rate_distribution(pool, account_id, days).await
}

pub async fn finish_stream(
    pool: &UserDb,
    id: &str,
    ended_at: &str,
    duration_ms: i64,
    first_token_ms: Option<i64>,
    success: bool,
    status_code: Option<i64>,
    error_code: Option<&str>,
    error_message: Option<&str>,
    tokens: (Option<i64>, Option<i64>, Option<i64>, Option<i64>),
    updater: &AccountMetricsUpdater,
) -> Result<UsageMetrics, AppError> {
    let metrics = UsageMetrics::calculate(
        Some(ended_at),
        success,
        true,
        tokens.0,
        tokens.3,
        tokens.1,
        Some(duration_ms),
        first_token_ms,
    );
    let account_id = usage_dao::finish_stream(
        pool,
        id,
        ended_at,
        duration_ms,
        first_token_ms,
        success,
        status_code,
        error_code,
        error_message,
        tokens,
        metrics.cache_rate,
        metrics.throughput,
    )
    .await?;
    // The final row (including failed streams) is committed before scheduling aggregation.
    if let Some(account_id) = account_id.as_deref() {
        updater.request(account_id).await;
    }
    Ok(metrics)
}

pub async fn list(
    pool: &UserDb,
    offset: i64,
    limit: i64,
    account_name: Option<&str>,
    model: Option<&str>,
    kind: Option<&str>,
    success: Option<bool>,
    started_after: Option<&str>,
    started_before: Option<&str>,
    reasoning_effort: Option<&str>,
) -> Result<UsageResponse<UsageListItem>, AppError> {
    let (records, total) = usage_dao::list(
        pool,
        offset.max(0),
        limit.clamp(1, 200),
        account_name,
        model,
        kind,
        success,
        started_after,
        started_before,
        reasoning_effort,
    )
    .await?;
    let account_ids = records
        .iter()
        .filter_map(|record| record.account_id.clone())
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let account_statuses =
        crate::dao::account_dao::active_status_for_ids(pool, &account_ids).await?;
    let items = records
        .into_iter()
        .map(|record| {
            let account_active = record
                .account_id
                .as_ref()
                .and_then(|id| account_statuses.get(id).copied());
            UsageListItem {
                record,
                account_active,
            }
        })
        .collect();
    let summary = summary(
        pool,
        account_name,
        model,
        kind,
        success,
        started_after,
        started_before,
        reasoning_effort,
    )
    .await?;
    Ok(UsageResponse {
        items,
        total,
        summary,
    })
}
async fn summary(
    pool: &UserDb,
    account_name: Option<&str>,
    model: Option<&str>,
    kind: Option<&str>,
    success: Option<bool>,
    started_after: Option<&str>,
    started_before: Option<&str>,
    reasoning_effort: Option<&str>,
) -> Result<UsageSummary, AppError> {
    let (count, ok, avg, tokens) = usage_dao::summary(
        pool,
        account_name,
        model,
        kind,
        success,
        started_after,
        started_before,
        reasoning_effort,
    )
    .await?;
    Ok(UsageSummary {
        request_count: count,
        success_rate: if count == 0 {
            0.0
        } else {
            ok as f64 / count as f64
        },
        average_duration_ms: avg.round() as i64,
        total_tokens: tokens,
    })
}
pub async fn detail(pool: &UserDb, id: &str) -> Result<Option<UsageRecord>, AppError> {
    usage_dao::get(pool, id).await
}
pub async fn cleanup(
    pool: &UserDb,
    days: i64,
    updater: &AccountMetricsUpdater,
) -> Result<i64, AppError> {
    if !matches!(days, 7 | 30 | 90) {
        return Err(AppError::BadRequest("清理天数只支持 7、30 或 90 天".into()));
    }
    super::daily_statistics_service::catch_up(pool, chrono::Local::now()).await?;
    // Read IDs before deletion; a discovery failure must not delete records without a refresh.
    let account_ids = crate::dao::account_metrics_dao::account_ids(pool).await?;
    let deleted = usage_dao::cleanup(pool, &utc_days_ago_string(days)).await?;
    updater.request_all(account_ids).await;
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reasoning_filters_keep_rows_counts_summary_and_pagination_consistent() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let pool = UserDb::new(pool, "local");
        sqlx::migrate!("./migrations")
            .run(pool.raw())
            .await
            .unwrap();
        for (id, effort, success) in [
            ("1", None, true),
            ("2", Some(""), true),
            ("3", Some(" \t\r\n "), true),
            ("4", Some("low"), true),
            ("5", Some("high"), false),
            ("6", Some("none"), true),
            ("7", Some("low"), false),
        ] {
            sqlx::query("INSERT INTO usage_records(user_id,id,trace_id,started_at,account_type,model,reasoning_effort,stream,success,attempts,total_tokens,duration_ms) VALUES('local',?,?,'2026-11-05T08:00:00Z','openai','test-model',?,0,?,1,10,100)")
                .bind(id).bind(id).bind(effort).bind(success).execute(pool.raw()).await.unwrap();
        }
        for (effort, expected, ok) in [
            (None, 7, 5),
            (Some("__nonempty__"), 4, 2),
            (Some("low"), 2, 1),
            (Some("none"), 1, 1),
            (Some("xhigh"), 0, 0),
            (Some("low' OR 1=1 --"), 0, 0),
        ] {
            let result = list(&pool, 0, 200, None, None, None, None, None, None, effort)
                .await
                .unwrap();
            assert_eq!(result.total, expected);
            assert_eq!(result.items.len() as i64, expected);
            assert_eq!(result.summary.request_count, expected);
            assert_eq!(result.summary.total_tokens, expected * 10);
            assert_eq!(
                result.summary.success_rate,
                if expected == 0 {
                    0.0
                } else {
                    ok as f64 / expected as f64
                }
            );
        }
        let result = list(
            &pool,
            1,
            1,
            None,
            Some("test-model"),
            Some("openai"),
            Some(true),
            Some("2026-11-05T00:00:00Z"),
            Some("2026-11-05T23:59:59Z"),
            Some("__nonempty__"),
        )
        .await
        .unwrap();
        assert_eq!(result.total, 2);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].record.id, "4");
        assert_eq!(result.summary.request_count, 2);
        assert_eq!(result.summary.total_tokens, 20);
    }
}

#[cfg(test)]
#[path = "usage_service_metrics_tests.rs"]
mod metrics_tests;
