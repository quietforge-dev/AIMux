use super::estimate;

#[test]
fn java_reference_sample_matches_expected_break_even_rate() {
    let result = estimate(0.04, 1_000_000, 3_000, Some(0.70)).unwrap();
    assert_eq!(result.target_multipliers.len(), 10);
    assert!((result.current_cost_per_million - 0.028).abs() < 1e-12);
    for (target, multiplier, rate) in [
        (&result.target_multipliers[0], 0.05, 77.37),
        (&result.target_multipliers[9], 0.14, 96.32),
    ] {
        assert_eq!(target.multiplier, multiplier);
        assert!((target.required_cache_rate.unwrap() * 100.0 - rate).abs() < 0.005);
        assert!(!target.hypothetical);
    }
}

#[test]
fn estimates_targets_above_account_limit() {
    let result = estimate(0.98, 1_000_000, 3_000, Some(0.70)).unwrap();
    let targets = &result.target_multipliers;
    assert_eq!(targets[0].multiplier, 0.99);
    assert!(!targets[0].hypothetical);
    assert_eq!(targets[1].multiplier, 1.0);
    assert!(targets[1].hypothetical);
    assert!(targets[1].required_cache_rate.is_some());
}

#[test]
fn accepts_zero_cache_and_reports_unreachable_targets() {
    let result = estimate(0.04, 1_000_000, 0, Some(0.0)).unwrap();
    assert!((result.target_multipliers[0].required_cache_rate.unwrap() - 4.0 / 19.0).abs() < 1e-12);
    let result = estimate(0.04, 1_000_000, 0, Some(1.0)).unwrap();
    assert!(result.target_multipliers[0].required_cache_rate.is_none());
}

#[test]
fn missing_or_invalid_today_data_has_no_estimate() {
    assert!(estimate(0.04, 0, 0, None).is_none());
    assert!(estimate(0.04, 1, 0, Some(1.01)).is_none());
    assert!(estimate(f64::MAX, 1, 0, Some(0.0)).is_none());
}
