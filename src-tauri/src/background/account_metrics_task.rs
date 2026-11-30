use std::time::Duration;

use crate::database::UserDb;
use crate::{dao::account_metrics_dao, service::account_metrics_service::AccountMetricsUpdater};

/// One serialized worker. Removing a batch before computing leaves concurrent
/// completions in the pending set for the next pass, rather than losing their updates.
pub async fn run(pool: UserDb, updater: AccountMetricsUpdater) {
    loop {
        match account_metrics_dao::account_ids(&pool).await {
            Ok(ids) => {
                updater.request_all(ids).await;
                break;
            }
            Err(error) => {
                tracing::error!(%error, "启动校准账号近200次统计失败，稍后重试");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
    loop {
        let batch = updater.next_batch().await;
        let mut failed = Vec::new();
        for account_id in batch {
            if let Err(error) = account_metrics_dao::refresh(&pool, &account_id).await {
                tracing::error!(%account_id, %error, "刷新账号近200次统计失败");
                failed.push(account_id);
            }
        }
        if !failed.is_empty() {
            // Retry independently of the gateway: statistics errors never fail client requests.
            tokio::time::sleep(Duration::from_secs(2)).await;
            updater.request_all(failed).await;
        }
    }
}
