-- 0014 and 0016 are reserved for Web-only user-isolation migrations.
ALTER TABLE accounts ADD COLUMN recent_200_success_rate REAL;
ALTER TABLE accounts ADD COLUMN recent_200_avg_first_token_ms REAL;
ALTER TABLE accounts ADD COLUMN recent_200_avg_duration_ms REAL;
ALTER TABLE accounts ADD COLUMN recent_200_avg_cache_rate REAL;
ALTER TABLE accounts ADD COLUMN recent_200_avg_throughput REAL;
ALTER TABLE accounts ADD COLUMN recent_200_request_count INTEGER NOT NULL DEFAULT 0;

CREATE INDEX idx_usage_account_recent_completed
    ON usage_records(account_id, started_at DESC, id DESC)
    WHERE ended_at IS NOT NULL AND ended_at <> '';

-- One common window, including failures; only valid successful samples enter averages.
-- Keep the aggregation rules identical to dao/sql/account_recent_metrics.sql.
UPDATE accounts AS a SET (
    recent_200_success_rate, recent_200_avg_first_token_ms,
    recent_200_avg_duration_ms, recent_200_avg_cache_rate,
    recent_200_avg_throughput, recent_200_request_count
) = (
    SELECT AVG(CASE WHEN success = 1 THEN 1.0 ELSE 0.0 END),
        AVG(CASE WHEN success = 1 AND stream = 1 AND first_token_ms >= 0
                      AND duration_ms >= first_token_ms THEN first_token_ms END),
        AVG(CASE WHEN success = 1 AND duration_ms >= 0 THEN duration_ms END),
        AVG(CASE WHEN success = 1 AND cache_rate BETWEEN 0 AND 1 THEN cache_rate END),
        AVG(CASE WHEN success = 1 AND throughput > 0 AND throughput < 1.7976931348623157e308 THEN throughput END),
        COUNT(*)
    FROM (
        SELECT success, stream, first_token_ms, duration_ms, cache_rate, throughput
        FROM usage_records
        WHERE account_id = a.id AND ended_at IS NOT NULL AND ended_at <> ''
        ORDER BY started_at DESC, id DESC LIMIT 200
    )
);
