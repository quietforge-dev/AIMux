-- Web-only compatibility: migration 0014 can rebuild a desktop database that
-- already applied 0017, losing its new account columns. Rebuild with the same
-- owner, business fields and guards in both upgrade orders. All steps are atomic.
-- No original accounts, usage records, logs or archived statistics are removed.
DROP TRIGGER accounts_owner_immutable;
DROP TRIGGER usage_records_account_owner_insert;
DROP TRIGGER usage_records_account_owner_update;
DROP TRIGGER monitor_records_account_owner_insert;
DROP TRIGGER monitor_records_account_owner_update;
DROP TRIGGER multiplier_monitor_configs_account_owner_insert;
DROP TRIGGER multiplier_monitor_configs_account_owner_update;
DROP TRIGGER multiplier_monitor_logs_account_owner_insert;
DROP TRIGGER multiplier_monitor_logs_account_owner_update;
DROP TRIGGER multiplier_config_account_exists;
DROP TRIGGER multiplier_config_account_exists_update;

CREATE TABLE accounts_with_recent_metrics (
    user_id TEXT NOT NULL REFERENCES users(id),
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    type TEXT NOT NULL,
    base_url TEXT NOT NULL,
    api_key_encrypted TEXT NOT NULL,
    status TEXT NOT NULL,
    priority INTEGER NOT NULL,
    multiplier NUMERIC(4, 2) NOT NULL,
    supported_models TEXT,
    tags TEXT,
    notes TEXT,
    last_error_code TEXT,
    last_error_message TEXT,
    last_successful_test_model TEXT,
    last_used_at TEXT,
    total_requests INTEGER NOT NULL,
    total_tokens INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    test_default_model TEXT,
    model_mappings TEXT,
    monitor_average_duration_ms INTEGER, disabled_until INTEGER, provider TEXT, super_priority INTEGER NOT NULL DEFAULT 0,
    recent_200_success_rate REAL,
    recent_200_avg_first_token_ms REAL,
    recent_200_avg_duration_ms REAL,
    recent_200_avg_cache_rate REAL,
    recent_200_avg_throughput REAL,
    recent_200_request_count INTEGER NOT NULL DEFAULT 0,
    CONSTRAINT ck_accounts_type CHECK (type IN ('openai', 'anthropic')),
    CONSTRAINT ck_accounts_status CHECK (status IN ('active', 'disabled')),
    CONSTRAINT ck_accounts_priority CHECK (priority BETWEEN 0 AND 9)
);
INSERT INTO accounts_with_recent_metrics(user_id,id,name,type,base_url,api_key_encrypted,status,priority,multiplier,supported_models,tags,notes,last_error_code,last_error_message,last_successful_test_model,last_used_at,total_requests,total_tokens,created_at,updated_at,test_default_model,model_mappings,monitor_average_duration_ms,disabled_until,provider,super_priority)
SELECT user_id,id,name,type,base_url,api_key_encrypted,status,priority,multiplier,supported_models,tags,notes,last_error_code,last_error_message,last_successful_test_model,last_used_at,total_requests,total_tokens,created_at,updated_at,test_default_model,model_mappings,monitor_average_duration_ms,disabled_until,provider,super_priority FROM accounts;
DROP TABLE accounts;
ALTER TABLE accounts_with_recent_metrics RENAME TO accounts;
CREATE INDEX idx_accounts_dispatch ON accounts(status, priority, id);
CREATE INDEX ix_accounts_priority ON accounts(priority);
CREATE INDEX ix_accounts_status ON accounts(status);
CREATE INDEX ix_accounts_type ON accounts(type);
CREATE INDEX idx_accounts_provider_type ON accounts(provider, type);
CREATE INDEX idx_accounts_user_routing ON accounts(user_id,type,status,priority DESC,multiplier);
CREATE TRIGGER accounts_owner_immutable BEFORE UPDATE OF user_id ON accounts WHEN OLD.user_id<>NEW.user_id
BEGIN SELECT RAISE(ABORT,'owner cannot change'); END;
CREATE TRIGGER usage_records_account_owner_insert BEFORE INSERT ON usage_records
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER usage_records_account_owner_update BEFORE UPDATE ON usage_records
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER monitor_records_account_owner_insert BEFORE INSERT ON monitor_records
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER monitor_records_account_owner_update BEFORE UPDATE ON monitor_records
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER multiplier_monitor_configs_account_owner_insert BEFORE INSERT ON multiplier_monitor_configs
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER multiplier_monitor_configs_account_owner_update BEFORE UPDATE ON multiplier_monitor_configs
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER multiplier_monitor_logs_account_owner_insert BEFORE INSERT ON multiplier_monitor_logs
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER multiplier_monitor_logs_account_owner_update BEFORE UPDATE ON multiplier_monitor_logs
WHEN NEW.account_id IS NOT NULL AND EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id<>NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account owner mismatch'); END;
CREATE TRIGGER multiplier_config_account_exists BEFORE INSERT ON multiplier_monitor_configs
WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id=NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account does not exist for user'); END;
CREATE TRIGGER multiplier_config_account_exists_update BEFORE UPDATE OF account_id ON multiplier_monitor_configs
WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND user_id=NEW.user_id)
BEGIN SELECT RAISE(ABORT,'account does not exist for user'); END;

-- 0016 can also have rebuilt usage_records after 0017 was applied on desktop.
CREATE INDEX IF NOT EXISTS idx_usage_account_recent_completed
    ON usage_records(account_id, started_at DESC, id DESC)
    WHERE ended_at IS NOT NULL AND ended_at <> '';
CREATE INDEX idx_usage_user_account_recent_completed
    ON usage_records(user_id, account_id, started_at DESC, id DESC)
    WHERE ended_at IS NOT NULL AND ended_at <> '';

-- Recompute the snapshot using explicit tenant ownership on both sides.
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
        WHERE user_id = a.user_id AND account_id = a.id AND ended_at IS NOT NULL AND ended_at <> ''
        ORDER BY started_at DESC, id DESC LIMIT 200
    )
);
