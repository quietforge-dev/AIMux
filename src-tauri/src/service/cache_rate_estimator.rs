use serde::Serialize;

const TARGET_COUNT: u32 = 10;
const ACCOUNT_MULTIPLIER_LIMIT_CENTS: u32 = 99;

#[derive(Debug, Clone, Serialize)]
pub struct TargetEstimate {
    pub multiplier: f64,
    pub required_cache_rate: Option<f64>,
    pub hypothetical: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheRateEstimate {
    pub output_input_ratio: f64,
    pub current_cost_per_million: f64,
    pub target_multipliers: Vec<TargetEstimate>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ReferencePrices {
    pub input_per_million: f64,
    pub cached_input_per_million: f64,
    pub output_per_million: f64,
}

pub const REFERENCE_PRICES: ReferencePrices = ReferencePrices {
    input_per_million: 2.00,
    cached_input_per_million: 0.10,
    output_per_million: 10.00,
};

/// Estimates the cache rate needed to keep today's per-input cost unchanged
/// when the account multiplier is raised by one to ten 0.01 steps.
pub fn estimate(
    multiplier: f64,
    input_tokens: i64,
    output_tokens: i64,
    cache_rate: Option<f64>,
) -> Option<CacheRateEstimate> {
    if !multiplier.is_finite() || multiplier <= 0.0 || input_tokens <= 0 || output_tokens < 0 {
        return None;
    }
    let cache_rate = cache_rate.filter(|rate| rate.is_finite() && (0.0..=1.0).contains(rate))?;

    let multiplier_cents = (multiplier * 100.0).round();
    if multiplier_cents > f64::from(u32::MAX - TARGET_COUNT) {
        return None;
    }
    let multiplier_cents = multiplier_cents as u32;
    let prices = REFERENCE_PRICES;
    let output_input_ratio = output_tokens as f64 / input_tokens as f64;
    let unit_cost = prices.input_per_million * (1.0 - cache_rate)
        + prices.cached_input_per_million * cache_rate
        + prices.output_per_million * output_input_ratio;
    let current_cost_per_million = multiplier * unit_cost;
    let cache_discount = prices.input_per_million - prices.cached_input_per_million;
    let target_multipliers = (1..=TARGET_COUNT)
        .map(|step| {
            let target_cents = multiplier_cents + step;
            let target_multiplier = f64::from(target_cents) / 100.0;
            // Cache savings must offset the increase in multiplier at the same token mix.
            let rate_increase =
                (target_multiplier - multiplier) / target_multiplier * unit_cost / cache_discount;
            let required_cache_rate = cache_rate + rate_increase;
            TargetEstimate {
                multiplier: target_multiplier,
                required_cache_rate: (required_cache_rate <= 1.0).then_some(required_cache_rate),
                hypothetical: target_cents > ACCOUNT_MULTIPLIER_LIMIT_CENTS,
            }
        })
        .collect();

    Some(CacheRateEstimate {
        output_input_ratio,
        current_cost_per_million,
        target_multipliers,
    })
}

#[cfg(test)]
#[path = "cache_rate_estimator_tests.rs"]
mod tests;
