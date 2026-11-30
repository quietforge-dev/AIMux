-- 0014 is reserved for the Web branch's existing user-isolation migration.
-- Ratios are stored unrounded (0.85 = 85%); throughput is output tokens/second.
ALTER TABLE usage_records ADD COLUMN cache_rate REAL;
ALTER TABLE usage_records ADD COLUMN throughput REAL;

-- Only backfill derived values. Raw tokens, timestamps and archived totals stay intact.
UPDATE usage_records
SET cache_rate = CASE
        WHEN ended_at IS NOT NULL AND ended_at <> ''
             AND input_tokens > 0 AND cached_tokens >= 0 AND cached_tokens <= input_tokens
        THEN cached_tokens * 1.0 / input_tokens
        ELSE NULL END,
    throughput = CASE
        WHEN ended_at IS NOT NULL AND ended_at <> '' AND success = 1
             AND output_tokens > 0 AND duration_ms > 0
        THEN output_tokens * 1000.0 / CASE
            WHEN stream = 1 AND first_token_ms >= 0 AND duration_ms > first_token_ms
            THEN duration_ms - first_token_ms
            ELSE duration_ms END
        ELSE NULL END;
