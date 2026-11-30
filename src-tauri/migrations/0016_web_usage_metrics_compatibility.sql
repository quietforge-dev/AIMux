-- Web-only compatibility: a desktop database can already have migration 0015
-- before Web migration 0014 rebuilds usage_records without the metric columns.
-- Rebuild into the same user-scoped schema in either case. SQLx wraps this whole
-- migration in a transaction; any failure restores the original table and guards.
CREATE TABLE usage_records_with_metrics (
    user_id TEXT NOT NULL REFERENCES users(id),
    id TEXT PRIMARY KEY NOT NULL,
    trace_id TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    duration_ms INTEGER,
    first_token_ms INTEGER,
    account_id TEXT,
    account_name TEXT,
    account_type TEXT,
    model TEXT,
    reasoning_effort TEXT,
    endpoint TEXT,
    stream BOOLEAN NOT NULL,
    success BOOLEAN NOT NULL,
    status_code INTEGER,
    error_code TEXT,
    error_message TEXT,
    input_tokens INTEGER,
    output_tokens INTEGER,
    total_tokens INTEGER,
    cached_tokens INTEGER,
    client_ip TEXT,
    attempts INTEGER NOT NULL,
    cache_rate REAL,
    throughput REAL
);
INSERT INTO usage_records_with_metrics (
    user_id,id,trace_id,started_at,ended_at,duration_ms,first_token_ms,
    account_id,account_name,account_type,model,reasoning_effort,endpoint,stream,
    success,status_code,error_code,error_message,input_tokens,output_tokens,
    total_tokens,cached_tokens,client_ip,attempts,cache_rate,throughput
)
SELECT user_id,id,trace_id,started_at,ended_at,duration_ms,first_token_ms,
    account_id,account_name,account_type,model,reasoning_effort,endpoint,stream,
    success,status_code,error_code,error_message,input_tokens,output_tokens,
    total_tokens,cached_tokens,client_ip,attempts,
    CASE WHEN ended_at IS NOT NULL AND ended_at <> ''
              AND input_tokens > 0 AND cached_tokens >= 0 AND cached_tokens <= input_tokens
         THEN cached_tokens * 1.0 / input_tokens ELSE NULL END,
    CASE WHEN ended_at IS NOT NULL AND ended_at <> '' AND success = 1
              AND output_tokens > 0 AND duration_ms > 0
         THEN output_tokens * 1000.0 / CASE
             WHEN stream = 1 AND first_token_ms >= 0 AND duration_ms > first_token_ms
             THEN duration_ms - first_token_ms ELSE duration_ms END
         ELSE NULL END
FROM usage_records;
DROP TABLE usage_records;
ALTER TABLE usage_records_with_metrics RENAME TO usage_records;

-- Restore every usage-record index and isolation/account-ownership guard from 0014.
CREATE INDEX idx_usage_started ON usage_records(started_at, id);
CREATE INDEX idx_usage_account ON usage_records(account_id, started_at);
CREATE INDEX idx_usage_model ON usage_records(model, started_at);
CREATE INDEX ix_usage_records_account_id ON usage_records(account_id);
CREATE INDEX ix_usage_records_model ON usage_records(model);
CREATE INDEX ix_usage_records_started_at ON usage_records(started_at);
CREATE INDEX ix_usage_records_trace_id ON usage_records(trace_id);
CREATE INDEX idx_usage_user_time ON usage_records(user_id,started_at DESC,id DESC);
CREATE INDEX idx_usage_user_account_time ON usage_records(user_id,account_id,started_at DESC,id DESC);
CREATE TRIGGER usage_records_owner_immutable BEFORE UPDATE OF user_id ON usage_records
WHEN OLD.user_id<>NEW.user_id
BEGIN SELECT RAISE(ABORT,'owner cannot change'); END;
CREATE TRIGGER usage_records_account_owner_insert BEFORE INSERT ON usage_records
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER usage_records_account_owner_update BEFORE UPDATE ON usage_records
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;

-- Copying historical rows must not increment archived totals. Reattach the
-- existing incremental-statistics triggers only after the copy is complete.
CREATE TRIGGER daily_usage_after_insert AFTER INSERT ON usage_records BEGIN
    UPDATE daily_usage_statistics
    SET input_tokens=input_tokens+COALESCE(NEW.input_tokens,0),output_tokens=output_tokens+COALESCE(NEW.output_tokens,0),
        cached_tokens=cached_tokens+COALESCE(NEW.cached_tokens,0),total_tokens=total_tokens+COALESCE(NEW.total_tokens,0),
        updated_at=strftime('%Y-%m-%dT%H:%M:%SZ','now')
    WHERE user_id=NEW.user_id AND NEW.started_at>=started_at AND NEW.started_at<ended_at;
END;
CREATE TRIGGER daily_usage_after_update AFTER UPDATE OF input_tokens,output_tokens,cached_tokens,total_tokens ON usage_records BEGIN
    UPDATE daily_usage_statistics
    SET input_tokens=input_tokens+COALESCE(NEW.input_tokens,0)-COALESCE(OLD.input_tokens,0),
        output_tokens=output_tokens+COALESCE(NEW.output_tokens,0)-COALESCE(OLD.output_tokens,0),
        cached_tokens=cached_tokens+COALESCE(NEW.cached_tokens,0)-COALESCE(OLD.cached_tokens,0),
        total_tokens=total_tokens+COALESCE(NEW.total_tokens,0)-COALESCE(OLD.total_tokens,0),
        updated_at=strftime('%Y-%m-%dT%H:%M:%SZ','now')
    WHERE user_id=NEW.user_id AND NEW.started_at>=started_at AND NEW.started_at<ended_at;
END;
