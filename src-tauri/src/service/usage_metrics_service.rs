/// Persisted per-request metrics. Keep these rules in sync with migration 0015.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UsageMetrics {
    pub cache_rate: Option<f64>,
    pub throughput: Option<f64>,
}

#[cfg(test)]
#[path = "usage_metrics_service_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "usage_metrics_web_migration_tests.rs"]
mod web_migration_tests;

impl UsageMetrics {
    pub fn calculate(
        ended_at: Option<&str>,
        success: bool,
        stream: bool,
        input: Option<i64>,
        cached: Option<i64>,
        output: Option<i64>,
        duration_ms: Option<i64>,
        first_token_ms: Option<i64>,
    ) -> Self {
        if ended_at.is_none_or(str::is_empty) {
            return Self {
                cache_rate: None,
                throughput: None,
            };
        }
        let cache_rate = match (input, cached) {
            (Some(input), Some(cached)) if input > 0 && cached >= 0 && cached <= input => {
                Some(cached as f64 / input as f64)
            }
            _ => None,
        };
        let throughput = match (success, output, duration_ms) {
            (true, Some(output), Some(duration)) if output > 0 && duration > 0 => {
                let active_ms = match (stream, first_token_ms) {
                    (true, Some(first)) if first >= 0 && duration > first => duration - first,
                    _ => duration,
                };
                Some(output as f64 * 1000.0 / active_ms as f64)
            }
            _ => None,
        };
        Self {
            cache_rate,
            throughput,
        }
    }
}
