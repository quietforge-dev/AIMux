use std::collections::{HashMap, VecDeque};

use crate::database::UserDb;
use tokio::sync::Mutex;

use crate::{config::Settings, dao::account_dao, error::AppError};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Policy(bool, u32, u8, u8, i64);

/// Shared decision for all successful gateway requests, including streaming ones.
/// Add future exclusions here; counting and priority writes consume only this result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CacheEvaluation {
    Skip(CacheSkipReason),
    LowCache,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CacheSkipReason {
    InputBelowMinimum,
}

impl Policy {
    fn evaluate(&self, input: Option<i64>, cached: Option<i64>) -> CacheEvaluation {
        if input.is_some_and(|input| input >= 0 && input < self.4) {
            return CacheEvaluation::Skip(CacheSkipReason::InputBelowMinimum);
        }
        match (input, cached) {
            (Some(input), Some(cached))
                if input > 0
                    && cached >= 0
                    && cached <= input
                    && i128::from(cached) * 100 < i128::from(input) * i128::from(self.2) =>
            {
                CacheEvaluation::LowCache
            }
            _ => CacheEvaluation::Reset,
        }
    }

    fn from_settings(settings: &Settings) -> Self {
        Self(
            settings.low_cache_priority_enabled,
            settings.low_cache_consecutive,
            settings.low_cache_threshold_percent,
            settings.low_cache_priority_penalty,
            settings.low_cache_min_input_tokens,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            low_cache_priority_enabled: true,
            low_cache_min_input_tokens: 0,
            ..Settings::default()
        }
    }

    #[test]
    fn cache_evaluation_distinguishes_exclusions_low_cache_and_reset() {
        let policy = Policy::from_settings(&Settings {
            low_cache_min_input_tokens: 2048,
            ..settings()
        });
        for (input, cached, expected) in [
            (
                Some(13),
                Some(0),
                CacheEvaluation::Skip(CacheSkipReason::InputBelowMinimum),
            ),
            (
                Some(2047),
                None,
                CacheEvaluation::Skip(CacheSkipReason::InputBelowMinimum),
            ),
            (Some(2048), Some(0), CacheEvaluation::LowCache),
            (Some(4000), Some(3400), CacheEvaluation::Reset),
            (None, None, CacheEvaluation::Reset),
            (Some(2048), None, CacheEvaluation::Reset),
            (Some(2048), Some(2049), CacheEvaluation::Reset),
            (Some(-1), Some(0), CacheEvaluation::Reset),
        ] {
            assert_eq!(policy.evaluate(input, cached), expected);
        }
        let no_minimum = Policy::from_settings(&settings());
        assert_eq!(
            no_minimum.evaluate(Some(13), Some(0)),
            CacheEvaluation::LowCache
        );
    }

    async fn pool() -> UserDb {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let pool = UserDb::new(pool, "local");
        sqlx::query("CREATE TABLE accounts (user_id TEXT NOT NULL DEFAULT 'local', id TEXT PRIMARY KEY, priority INTEGER, last_error_code TEXT, last_error_message TEXT, updated_at TEXT)")
            .execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO accounts (id,priority) VALUES ('a',9),('b',9)")
            .execute(pool.raw())
            .await
            .unwrap();
        pool
    }

    async fn priority(pool: &UserDb) -> i64 {
        sqlx::query_scalar("SELECT priority FROM accounts WHERE id='a'")
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn short_inputs_preserve_cache_streak_without_bonus_and_boundary_counts() {
        let pool = pool().await;
        let settings = Settings {
            low_cache_min_input_tokens: 2048,
            low_cache_consecutive: 2,
            ..settings()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        for (input, cached, expected_count, expected_priority) in [
            (2048, 0, 1, 9),
            (13, 0, 1, 9),
            (15, 0, 1, 9),
            (2047, 2047, 1, 9),
            (2048, 0, 0, 6),
            (0, 0, 0, 6),
            (2048, 2048, 0, 7),
        ] {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .success(&pool, "a", Some(&ticket), Some(input), Some(cached))
                .await
                .unwrap();
            assert_eq!(tracker.accounts["a"].count, expected_count);
            assert_eq!(priority(&pool).await, expected_priority);
        }
    }

    #[tokio::test]
    async fn short_inputs_still_apply_slow_policy_and_threshold_changes_invalidate_cache_only() {
        let pool = pool().await;
        let mut settings = Settings {
            low_cache_min_input_tokens: 2048,
            slow_first_token_enabled: true,
            slow_first_token_consecutive: 2,
            ..settings()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        let old_ticket = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success(
                &pool,
                "a",
                Some(&old_ticket),
                Some(2048),
                Some(0),
                Some(11000),
            )
            .await
            .unwrap();
        settings.low_cache_min_input_tokens = 4096;
        tracker.configure(&settings);
        assert_eq!(tracker.accounts["a"].count, 0);
        assert_eq!(tracker.accounts["a"].slow_count, 1);
        let ticket = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success(&pool, "a", Some(&ticket), Some(13), Some(0), Some(11000))
            .await
            .unwrap();
        assert_eq!(priority(&pool).await, 7);
        assert_eq!(tracker.accounts["a"].count, 0);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
        tracker
            .finish_success(&pool, "a", Some(&old_ticket), Some(2048), Some(0), Some(0))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 0);
    }

    #[tokio::test]
    async fn slow_only_deducts_every_five_without_bonus_and_is_account_scoped() {
        let pool = pool().await;
        let settings = Settings {
            slow_first_token_enabled: true,
            ..Settings::default()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        for n in 1..=10 {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .finish_success(&pool, "a", Some(&ticket), None, None, Some(10001))
                .await
                .unwrap();
            let b = tracker.begin("b", &settings).unwrap();
            tracker
                .finish_success(&pool, "b", Some(&b), None, None, Some(10000))
                .await
                .unwrap();
            assert_eq!(priority(&pool).await, 9 - (n / 5) * 2);
            assert_eq!(tracker.accounts["a"].slow_count, (n % 5) as u32);
            assert_eq!(tracker.accounts["b"].slow_count, 0);
        }
    }

    #[tokio::test]
    async fn slow_threshold_missing_nonstream_and_failures_reset_only_as_expected() {
        let pool = pool().await;
        let settings = Settings {
            slow_first_token_enabled: true,
            ..settings()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        for ms in [Some(10000), Some(0), Some(-1), None] {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(11000))
                .await
                .unwrap();
            tracker
                .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), ms)
                .await
                .unwrap();
            assert_eq!(tracker.accounts["a"].slow_count, 0);
            tracker.reset(Some(&ticket));
            assert_eq!(tracker.accounts["a"].count, 0);
        }
        let ticket = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(11000))
            .await
            .unwrap();
        tracker
            .finish_success(&pool, "a", Some(&ticket), Some(100), Some(85), Some(11000))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 0);
        assert_eq!(tracker.accounts["a"].slow_count, 2);
        tracker
            .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(10000))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 1);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
        tracker.reset(Some(&ticket));
        assert_eq!(tracker.accounts["a"].count, 0);
    }

    #[tokio::test]
    async fn changing_one_policy_preserves_other_streak_and_rejects_stale_policy() {
        let pool = pool().await;
        let mut settings = Settings {
            slow_first_token_enabled: true,
            ..settings()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        let old = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success(&pool, "a", Some(&old), Some(100), Some(0), Some(11000))
            .await
            .unwrap();
        settings.slow_first_token_threshold_seconds = 12;
        tracker.configure(&settings);
        assert_eq!(tracker.accounts["a"].count, 1);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
        tracker
            .finish_success(&pool, "a", Some(&old), Some(100), Some(0), Some(13000))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 2);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
        let fresh = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success(&pool, "a", Some(&fresh), Some(100), Some(0), Some(13000))
            .await
            .unwrap();
        settings.low_cache_threshold_percent = 90;
        tracker.configure(&settings);
        assert_eq!(tracker.accounts["a"].count, 0);
        assert_eq!(tracker.accounts["a"].slow_count, 1);
        tracker.reset(Some(&old));
        assert_eq!(tracker.accounts["a"].slow_count, 1);
        settings.slow_first_token_enabled = false;
        tracker.configure(&settings);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
        tracker.remove("a");
        let fresh = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success(&pool, "a", Some(&old), Some(100), Some(0), Some(13000))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 0);
        assert!(fresh.slow_epoch.is_none());
    }

    #[tokio::test]
    async fn concurrent_combined_triggers_use_single_sum_and_respect_zero_floor() {
        let pool = pool().await;
        let settings = Settings {
            slow_first_token_enabled: true,
            ..settings()
        };
        let tracker = std::sync::Arc::new(Mutex::new(CachePriorityTracker::new(&settings)));
        let mut tasks = Vec::new();
        for _ in 0..10 {
            let ticket = tracker.lock().await.begin("a", &settings).unwrap();
            let tracker = tracker.clone();
            let pool = pool.clone();
            tasks.push(tokio::spawn(async move {
                tracker
                    .lock()
                    .await
                    .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(11000))
                    .await
                    .unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(priority(&pool).await, 0);
        let tracker = tracker.lock().await;
        assert_eq!(tracker.accounts["a"].count, 0);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
    }

    #[tokio::test]
    async fn combined_trigger_deducts_five_and_failed_write_preserves_both_streaks() {
        let pool = pool().await;
        let settings = Settings {
            slow_first_token_enabled: true,
            ..settings()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        let ticket = tracker.begin("a", &settings).unwrap();
        for _ in 0..4 {
            tracker
                .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(11000))
                .await
                .unwrap();
        }
        assert_eq!(priority(&pool).await, 9);
        sqlx::query("CREATE TRIGGER reject_update BEFORE UPDATE ON accounts BEGIN SELECT RAISE(FAIL, 'test'); END")
            .execute(pool.raw()).await.unwrap();
        assert!(tracker
            .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(11000))
            .await
            .is_err());
        assert_eq!(tracker.accounts["a"].count, 4);
        assert_eq!(tracker.accounts["a"].slow_count, 4);
        sqlx::query("DROP TRIGGER reject_update")
            .execute(pool.raw())
            .await
            .unwrap();
        tracker
            .finish_success(&pool, "a", Some(&ticket), Some(100), Some(0), Some(11000))
            .await
            .unwrap();
        assert_eq!(priority(&pool).await, 4);
        assert_eq!(tracker.accounts["a"].count, 0);
        assert_eq!(tracker.accounts["a"].slow_count, 0);
    }

    #[tokio::test]
    async fn counts_per_account_and_deducts_once_per_group_without_success_bonus() {
        let pool = pool().await;
        let settings = settings();
        let mut tracker = CachePriorityTracker::new(&settings);
        for n in 1..=10 {
            let a = tracker.begin("a", &settings).unwrap();
            tracker
                .success(&pool, "a", Some(&a), Some(100), Some(84))
                .await
                .unwrap();
            let b = tracker.begin("b", &settings).unwrap();
            tracker
                .success(&pool, "b", Some(&b), Some(100), Some(85))
                .await
                .unwrap();
            assert_eq!(priority(&pool).await, 9 - (n / 5) * 3);
            assert_eq!(tracker.accounts["a"].count, (n % 5) as u32);
        }
    }

    #[tokio::test]
    async fn threshold_missing_and_invalid_usage_break_streak_but_zero_cache_is_valid() {
        let pool = pool().await;
        let settings = settings();
        let mut tracker = CachePriorityTracker::new(&settings);
        for (input, cached) in [
            (Some(100), Some(85)),
            (Some(100), None),
            (Some(0), Some(0)),
            (Some(100), Some(-1)),
            (Some(100), Some(101)),
            (None, Some(0)),
        ] {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .success(&pool, "a", Some(&ticket), Some(100), Some(0))
                .await
                .unwrap();
            assert_eq!(tracker.accounts["a"].count, 1);
            tracker
                .success(&pool, "a", Some(&ticket), input, cached)
                .await
                .unwrap();
            assert_eq!(tracker.accounts["a"].count, 0);
        }
        let ticket = tracker.begin("a", &settings).unwrap();
        tracker
            .success(&pool, "a", Some(&ticket), Some(100), Some(0))
            .await
            .unwrap();
        tracker.reset(Some(&ticket));
        assert_eq!(tracker.accounts["a"].count, 0);
    }

    #[tokio::test]
    async fn reconfigure_disable_and_account_removal_invalidate_inflight_tickets() {
        let pool = pool().await;
        let mut settings = settings();
        let mut tracker = CachePriorityTracker::new(&settings);
        let old = tracker.begin("a", &settings).unwrap();
        tracker
            .success(&pool, "a", Some(&old), Some(100), Some(0))
            .await
            .unwrap();
        // Unrelated settings preserve the streak.
        settings.request_retry_attempts = 3;
        tracker.configure(&settings);
        assert_eq!(tracker.accounts["a"].count, 1);
        settings.low_cache_threshold_percent = 90;
        tracker.configure(&settings);
        let fresh = tracker.begin("a", &settings).unwrap();
        tracker
            .success(&pool, "a", Some(&fresh), Some(100), Some(0))
            .await
            .unwrap();
        tracker
            .success(&pool, "a", Some(&old), Some(100), Some(0))
            .await
            .unwrap();
        tracker.reset(Some(&old));
        assert_eq!(tracker.accounts["a"].count, 1);
        tracker.remove("a");
        let after_edit = tracker.begin("a", &settings).unwrap();
        tracker
            .success(&pool, "a", Some(&fresh), Some(100), Some(0))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 0);
        tracker
            .success(&pool, "a", Some(&after_edit), Some(100), Some(0))
            .await
            .unwrap();
        settings.low_cache_priority_enabled = false;
        tracker.configure(&settings);
        assert!(tracker.accounts.is_empty());
        assert!(tracker.begin("a", &settings).is_none());
        tracker
            .success(&pool, "a", None, Some(100), Some(0))
            .await
            .unwrap();
        assert!(tracker.accounts.is_empty());
        assert!(CachePriorityTracker::new(&settings).accounts.is_empty());
        let mut old_settings = settings.clone();
        old_settings.low_cache_priority_enabled = true;
        assert!(tracker.begin("a", &old_settings).is_none());
    }

    #[tokio::test]
    async fn concurrent_completions_trigger_exactly_two_deductions() {
        let pool = pool().await;
        let settings = settings();
        let tracker = std::sync::Arc::new(Mutex::new(CachePriorityTracker::new(&settings)));
        let mut tasks = Vec::new();
        for _ in 0..10 {
            let ticket = tracker.lock().await.begin("a", &settings).unwrap();
            let tracker = tracker.clone();
            let pool = pool.clone();
            tasks.push(tokio::spawn(async move {
                tracker
                    .lock()
                    .await
                    .success(&pool, "a", Some(&ticket), Some(100), Some(0))
                    .await
                    .unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(priority(&pool).await, 3);
        assert_eq!(tracker.lock().await.accounts["a"].count, 0);
    }

    #[tokio::test]
    async fn disabled_policy_preserves_success_bonus_and_both_response_formats_match() {
        let pool = pool().await;
        sqlx::query("UPDATE accounts SET priority=4 WHERE id='a'")
            .execute(pool.raw())
            .await
            .unwrap();
        let disabled = Settings::default();
        let mut tracker = CachePriorityTracker::new(&disabled);
        let ticket = tracker.begin("a", &disabled);
        tracker
            .success(&pool, "a", ticket.as_ref(), Some(100), Some(0))
            .await
            .unwrap();
        assert_eq!(priority(&pool).await, 5);
        let settings = Settings {
            low_cache_consecutive: 2,
            ..settings()
        };
        tracker.configure(&settings);
        let json = serde_json::json!({"usage":{"prompt_tokens":100,"prompt_tokens_details":{"cached_tokens":84}}});
        let ordinary = crate::gateway::dto::usage(&json);
        let sse = format!("data: {json}\n\ndata: [DONE]\n\n");
        let streaming = crate::gateway::dto::usage_from_sse(sse.as_bytes());
        assert_eq!(ordinary.0, streaming.0);
        assert_eq!(ordinary.3, streaming.3);
        for tokens in [ordinary, streaming] {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .success(&pool, "a", Some(&ticket), tokens.0, tokens.3)
                .await
                .unwrap();
        }
        assert_eq!(priority(&pool).await, 2);
    }

    #[tokio::test]
    async fn deduction_stays_above_zero_and_failed_write_does_not_lose_streak() {
        let pool = pool().await;
        let settings = Settings {
            low_cache_consecutive: 1,
            ..settings()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        let ticket = tracker.begin("a", &settings).unwrap();
        for _ in 0..5 {
            tracker
                .success(&pool, "a", Some(&ticket), Some(100), Some(0))
                .await
                .unwrap();
        }
        assert_eq!(priority(&pool).await, 0);
        let settings = Settings {
            low_cache_consecutive: 2,
            ..settings
        };
        tracker.configure(&settings);
        let ticket = tracker.begin("a", &settings).unwrap();
        tracker
            .success(&pool, "a", Some(&ticket), Some(100), Some(0))
            .await
            .unwrap();
        sqlx::query("CREATE TRIGGER reject_update BEFORE UPDATE ON accounts BEGIN SELECT RAISE(FAIL, 'test'); END")
            .execute(pool.raw()).await.unwrap();
        assert!(tracker
            .success(&pool, "a", Some(&ticket), Some(100), Some(0))
            .await
            .is_err());
        assert_eq!(tracker.accounts["a"].count, 1);
        sqlx::query("DROP TRIGGER reject_update")
            .execute(pool.raw())
            .await
            .unwrap();
        tracker
            .success(&pool, "a", Some(&ticket), Some(100), Some(0))
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 0);
    }

    #[tokio::test]
    async fn throughput_window_deducts_once_until_average_recovers() {
        let pool = pool().await;
        let settings = Settings {
            low_cache_priority_enabled: false,
            slow_first_token_enabled: false,
            throughput_average_enabled: true,
            throughput_average_window: 2,
            throughput_average_threshold: 10.0,
            throughput_average_priority_penalty: 2,
            ..Settings::default()
        };
        let mut tracker = CachePriorityTracker::new(&settings);

        for (throughput, expected_priority) in [
            (Some(6.0), 9),
            (Some(6.0), 7),
            (Some(6.0), 7),
            (Some(20.0), 8),
            (Some(6.0), 9),
            (Some(6.0), 7),
        ] {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .finish_success_with_throughput(
                    &pool,
                    "a",
                    Some(&ticket),
                    None,
                    None,
                    None,
                    throughput,
                )
                .await
                .unwrap();
            assert_eq!(priority(&pool).await, expected_priority);
            assert!(tracker.accounts["a"].throughput_samples.len() <= 2);
        }
        assert_eq!(tracker.accounts["a"].throughput_samples.len(), 2);
    }

    #[tokio::test]
    async fn missing_throughput_occupies_window_but_is_not_averaged() {
        let pool = pool().await;
        let settings = Settings {
            low_cache_priority_enabled: false,
            slow_first_token_enabled: false,
            throughput_average_enabled: true,
            throughput_average_window: 2,
            throughput_average_threshold: 10.0,
            throughput_average_priority_penalty: 2,
            ..Settings::default()
        };
        let mut tracker = CachePriorityTracker::new(&settings);

        for throughput in [Some(6.0), None] {
            let ticket = tracker.begin("a", &settings).unwrap();
            tracker
                .finish_success_with_throughput(
                    &pool,
                    "a",
                    Some(&ticket),
                    None,
                    None,
                    None,
                    throughput,
                )
                .await
                .unwrap();
        }
        assert_eq!(priority(&pool).await, 7);
        assert_eq!(
            tracker.accounts["a"].throughput_samples,
            VecDeque::from([Some(6.0), None])
        );
    }

    #[tokio::test]
    async fn changing_throughput_policy_clears_only_its_window() {
        let pool = pool().await;
        let mut settings = Settings {
            low_cache_priority_enabled: true,
            low_cache_min_input_tokens: 0,
            throughput_average_enabled: true,
            throughput_average_window: 2,
            ..Settings::default()
        };
        let mut tracker = CachePriorityTracker::new(&settings);
        let cache_ticket = tracker.begin("a", &settings).unwrap();
        tracker
            .finish_success_with_throughput(
                &pool,
                "a",
                Some(&cache_ticket),
                Some(100),
                Some(0),
                None,
                Some(20.0),
            )
            .await
            .unwrap();
        assert_eq!(tracker.accounts["a"].count, 1);
        assert_eq!(tracker.accounts["a"].throughput_samples.len(), 1);

        settings.throughput_average_window = 3;
        tracker.configure(&settings);
        assert_eq!(tracker.accounts["a"].count, 1);
        assert!(tracker.accounts["a"].throughput_samples.is_empty());
        assert!(!tracker.accounts["a"].throughput_below_threshold);
    }
}

struct AccountState {
    generation: u64,
    count: u32,
    slow_count: u32,
    throughput_samples: VecDeque<Option<f64>>,
    throughput_below_threshold: bool,
}

pub struct RequestTicket {
    account_id: String,
    generation: u64,
    cache_epoch: Option<u64>,
    slow_epoch: Option<u64>,
    throughput_epoch: Option<u64>,
}

pub struct CachePriorityTracker {
    policy: Policy,
    slow_policy: (bool, u32, u64, u8),
    throughput_policy: ThroughputPolicy,
    cache_epoch: u64,
    slow_epoch: u64,
    throughput_epoch: u64,
    generation: u64,
    accounts: HashMap<String, AccountState>,
}

#[derive(Clone, Copy, PartialEq)]
struct ThroughputPolicy {
    enabled: bool,
    window: usize,
    threshold: f64,
    penalty: u8,
}

impl ThroughputPolicy {
    fn from_settings(settings: &Settings) -> Self {
        Self {
            enabled: settings.throughput_average_enabled,
            window: settings.throughput_average_window.clamp(1, 1000) as usize,
            threshold: settings.throughput_average_threshold,
            penalty: settings.throughput_average_priority_penalty,
        }
    }
}

pub type SharedCachePriority = std::sync::Arc<Mutex<CachePriorityTracker>>;

impl CachePriorityTracker {
    fn slow_policy(settings: &Settings) -> (bool, u32, u64, u8) {
        (
            settings.slow_first_token_enabled,
            settings.slow_first_token_consecutive,
            settings.slow_first_token_threshold_seconds,
            settings.slow_first_token_priority_penalty,
        )
    }
    pub fn new(settings: &Settings) -> Self {
        Self {
            policy: Policy::from_settings(settings),
            slow_policy: Self::slow_policy(settings),
            throughput_policy: ThroughputPolicy::from_settings(settings),
            cache_epoch: 0,
            slow_epoch: 0,
            throughput_epoch: 0,
            generation: 0,
            accounts: HashMap::new(),
        }
    }

    pub fn configure(&mut self, settings: &Settings) {
        let policy = Policy::from_settings(settings);
        if self.policy != policy {
            self.policy = policy;
            self.cache_epoch += 1;
            for counter in self.accounts.values_mut() {
                counter.count = 0;
            }
        }
        let slow_policy = Self::slow_policy(settings);
        if self.slow_policy != slow_policy {
            self.slow_policy = slow_policy;
            self.slow_epoch += 1;
            for counter in self.accounts.values_mut() {
                counter.slow_count = 0;
            }
        }
        let throughput_policy = ThroughputPolicy::from_settings(settings);
        if self.throughput_policy != throughput_policy {
            self.throughput_policy = throughput_policy;
            self.throughput_epoch += 1;
            for account in self.accounts.values_mut() {
                account.throughput_samples.clear();
                account.throughput_below_threshold = false;
            }
        }
        if !self.policy.0 && !self.slow_policy.0 && !self.throughput_policy.enabled {
            self.accounts.clear();
        }
    }

    pub fn remove(&mut self, account_id: &str) {
        self.accounts.remove(account_id);
    }

    pub fn begin(&mut self, account_id: &str, settings: &Settings) -> Option<RequestTicket> {
        // A request started under old settings must never restore the old policy.
        let cache_epoch = (self.policy == Policy::from_settings(settings) && self.policy.0)
            .then_some(self.cache_epoch);
        let slow_epoch = (self.slow_policy == Self::slow_policy(settings) && self.slow_policy.0)
            .then_some(self.slow_epoch);
        let throughput_epoch = (self.throughput_policy
            == ThroughputPolicy::from_settings(settings)
            && self.throughput_policy.enabled)
            .then_some(self.throughput_epoch);
        if cache_epoch.is_none() && slow_epoch.is_none() && throughput_epoch.is_none() {
            return None;
        }
        let counter = self
            .accounts
            .entry(account_id.to_owned())
            .or_insert_with(|| {
                self.generation += 1;
                AccountState {
                    generation: self.generation,
                    count: 0,
                    slow_count: 0,
                    throughput_samples: VecDeque::new(),
                    throughput_below_threshold: false,
                }
            });
        Some(RequestTicket {
            account_id: account_id.to_owned(),
            generation: counter.generation,
            cache_epoch,
            slow_epoch,
            throughput_epoch,
        })
    }

    fn counter(&mut self, ticket: &RequestTicket) -> Option<&mut AccountState> {
        self.accounts
            .get_mut(&ticket.account_id)
            .filter(|counter| counter.generation == ticket.generation)
    }

    pub fn reset(&mut self, ticket: Option<&RequestTicket>) {
        let cache_epoch = self.cache_epoch;
        let slow_epoch = self.slow_epoch;
        let throughput_epoch = self.throughput_epoch;
        let throughput_policy = self.throughput_policy;
        if let Some(ticket) = ticket {
            if let Some(counter) = self.counter(ticket) {
                if ticket.cache_epoch == Some(cache_epoch) {
                    counter.count = 0;
                }
                if ticket.slow_epoch == Some(slow_epoch) {
                    counter.slow_count = 0;
                }
                if ticket.throughput_epoch == Some(throughput_epoch) {
                    // Failures advance the window but use the existing failure deduction.
                    let average =
                        throughput_policy.average_after(&counter.throughput_samples, None);
                    throughput_policy.push(&mut counter.throughput_samples, None);
                    if average.is_some_and(|average| average >= throughput_policy.threshold) {
                        counter.throughput_below_threshold = false;
                    }
                }
            }
        }
    }

    // Called once after a successful gateway response is fully read. Keep the lock
    // through the priority write so concurrent completions cannot reorder mutations.
    #[cfg(test)]
    pub async fn success(
        &mut self,
        pool: &UserDb,
        account_id: &str,
        ticket: Option<&RequestTicket>,
        input: Option<i64>,
        cached: Option<i64>,
    ) -> Result<(), AppError> {
        self.finish_success_with_throughput(pool, account_id, ticket, input, cached, None, None)
            .await
    }

    #[cfg(test)]
    pub async fn finish_success(
        &mut self,
        pool: &UserDb,
        account_id: &str,
        ticket: Option<&RequestTicket>,
        input: Option<i64>,
        cached: Option<i64>,
        first_token_ms: Option<i64>,
    ) -> Result<(), AppError> {
        self.finish_success_with_throughput(
            pool,
            account_id,
            ticket,
            input,
            cached,
            first_token_ms,
            None,
        )
        .await
    }

    pub async fn finish_success_with_throughput(
        &mut self,
        pool: &UserDb,
        account_id: &str,
        ticket: Option<&RequestTicket>,
        input: Option<i64>,
        cached: Option<i64>,
        first_token_ms: Option<i64>,
        throughput: Option<f64>,
    ) -> Result<(), AppError> {
        let policy = self.policy;
        let slow_policy = self.slow_policy;
        let throughput_policy = self.throughput_policy;
        let cache_epoch = self.cache_epoch;
        let slow_epoch = self.slow_epoch;
        let throughput_epoch = self.throughput_epoch;
        let Some(ticket) = ticket else {
            return account_dao::adjust_by(pool, account_id, 1, None, None).await;
        };
        let Some(counter) = self.counter(ticket) else {
            return account_dao::adjust_by(pool, account_id, 1, None, None).await;
        };
        let cache_active = ticket.cache_epoch == Some(cache_epoch);
        let slow_active = ticket.slow_epoch == Some(slow_epoch);
        let throughput_active = ticket.throughput_epoch == Some(throughput_epoch);
        let cache_evaluation = if cache_active {
            policy.evaluate(input, cached)
        } else {
            CacheEvaluation::Reset
        };
        let cache_skipped = matches!(cache_evaluation, CacheEvaluation::Skip(_));
        let low_cache = cache_evaluation == CacheEvaluation::LowCache;
        let slow = slow_active
            && first_token_ms
                .is_some_and(|ms| ms >= 0 && i128::from(ms) > i128::from(slow_policy.2) * 1000);
        let next_cache = match cache_evaluation {
            CacheEvaluation::Skip(_) => counter.count,
            CacheEvaluation::LowCache => counter.count + 1,
            CacheEvaluation::Reset => 0,
        };
        let next_slow = if slow { counter.slow_count + 1 } else { 0 };
        let cache_trigger = low_cache && next_cache >= policy.1;
        let slow_trigger = slow && next_slow >= slow_policy.1;
        let throughput_sample = throughput.filter(|value| value.is_finite() && *value > 0.0);
        let throughput_average = if throughput_active {
            throughput_policy.average_after(&counter.throughput_samples, throughput_sample)
        } else {
            None
        };
        let throughput_low =
            throughput_average.is_some_and(|average| average < throughput_policy.threshold);
        let throughput_trigger = throughput_low && !counter.throughput_below_threshold;
        let penalty = if cache_trigger {
            i64::from(policy.3)
        } else {
            0
        } + if slow_trigger {
            i64::from(slow_policy.3)
        } else {
            0
        } + if throughput_trigger {
            i64::from(throughput_policy.penalty)
        } else {
            0
        };
        let delta = if penalty > 0 {
            -penalty
        } else if cache_skipped || low_cache || slow || throughput_low {
            0
        } else {
            1
        };
        // Commit counters only after the single combined write succeeds.
        account_dao::adjust_by(pool, account_id, delta, None, None).await?;
        if cache_active {
            counter.count = if cache_trigger { 0 } else { next_cache };
        }
        if slow_active {
            counter.slow_count = if slow_trigger { 0 } else { next_slow };
        }
        if throughput_active {
            throughput_policy.push(&mut counter.throughput_samples, throughput_sample);
            if throughput_average.is_some() {
                counter.throughput_below_threshold = throughput_low;
            }
        }
        if penalty > 0 {
            tracing::info!(
                account_id,
                cache_trigger,
                slow_trigger,
                throughput_trigger,
                throughput_average,
                penalty,
                "网关请求质量策略触发，扣减账号优先级"
            );
        }
        Ok(())
    }
}

impl ThroughputPolicy {
    fn push(&self, samples: &mut VecDeque<Option<f64>>, sample: Option<f64>) {
        if samples.len() == self.window {
            samples.pop_front();
        }
        samples.push_back(sample);
    }

    fn average_after(&self, samples: &VecDeque<Option<f64>>, sample: Option<f64>) -> Option<f64> {
        if samples.len() + 1 < self.window {
            return None;
        }
        let mut count = 0;
        let mut sum = 0.0;
        for value in samples
            .iter()
            .skip(usize::from(samples.len() == self.window))
            .filter_map(|&value| value)
            .chain(sample)
        {
            sum += value;
            count += 1;
        }
        (count > 0).then(|| sum / f64::from(count))
    }
}
