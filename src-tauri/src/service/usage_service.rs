use super::account_metrics_service::AccountMetricsUpdater;
use super::usage_metrics_service::UsageMetrics;
use crate::{
    dao::usage_dao,
    error::AppError,
    model::usage_record::UsageRecord,
    schema::usage_schema::{UsageListItem, UsageResponse, UsageSummary},
    utils::time::utc_days_ago_string,
};
use sqlx::SqlitePool;

/// Every new record (including non-stream responses and stream fallback writes)
/// goes through the same finalization rules before persistence.
pub async fn create(
    pool: &SqlitePool,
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
    pool: &SqlitePool,
    account_id: &str,
    days: Option<i64>,
) -> Result<[i64; 4], AppError> {
    usage_dao::cache_rate_distribution(pool, account_id, days).await
}

pub async fn finish_stream(
    pool: &SqlitePool,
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
    pool: &SqlitePool,
    offset: i64,
    limit: i64,
    account_name: Option<&str>,
    model: Option<&str>,
    kind: Option<&str>,
    success: Option<bool>,
    started_after: Option<&str>,
    started_before: Option<&str>,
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
    )
    .await?;
    Ok(UsageResponse {
        items,
        total,
        summary,
    })
}
async fn summary(
    pool: &SqlitePool,
    account_name: Option<&str>,
    model: Option<&str>,
    kind: Option<&str>,
    success: Option<bool>,
    started_after: Option<&str>,
    started_before: Option<&str>,
) -> Result<UsageSummary, AppError> {
    let (count, ok, avg, tokens) = usage_dao::summary(
        pool,
        account_name,
        model,
        kind,
        success,
        started_after,
        started_before,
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
pub async fn detail(pool: &SqlitePool, id: &str) -> Result<Option<UsageRecord>, AppError> {
    usage_dao::get(pool, id).await
}
pub async fn cleanup(
    pool: &SqlitePool,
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
#[path = "usage_service_metrics_tests.rs"]
mod metrics_tests;
