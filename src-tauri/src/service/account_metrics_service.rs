use std::{collections::HashSet, sync::Arc};

use tokio::sync::{Mutex, Notify};

/// One queue per application/user runtime; contains only IDs, never request data.
#[derive(Clone, Default)]
pub struct AccountMetricsUpdater {
    pending: Arc<Mutex<HashSet<String>>>,
    notify: Arc<Notify>,
}

impl AccountMetricsUpdater {
    pub async fn request(&self, account_id: &str) {
        self.pending.lock().await.insert(account_id.to_owned());
        self.notify.notify_one();
    }

    pub async fn request_all(&self, account_ids: impl IntoIterator<Item = String>) {
        self.pending.lock().await.extend(account_ids);
        self.notify.notify_one();
    }

    pub async fn next_batch(&self) -> Vec<String> {
        loop {
            // Register before inspecting the set so a concurrent notification cannot be lost.
            let notified = self.notify.notified();
            let batch: Vec<_> = self.pending.lock().await.drain().collect();
            if !batch.is_empty() {
                return batch;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
#[path = "account_metrics_service_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "account_metrics_web_migration_tests.rs"]
mod web_migration_tests;
