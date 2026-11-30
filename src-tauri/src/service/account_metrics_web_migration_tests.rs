use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions, SqlitePool};

async fn guards(pool: &SqlitePool) -> Vec<(String, String, String)> {
    sqlx::query_as("SELECT type,name,sql FROM sqlite_master WHERE type IN ('index','trigger') AND sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY type,name")
        .fetch_all(pool).await.unwrap()
}

async fn upgrade(desktop: bool) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::query("PRAGMA foreign_keys=ON")
        .execute(&pool)
        .await
        .unwrap();
    let all = sqlx::migrate!("./migrations");
    let previous = Migrator {
        migrations: all
            .iter()
            .filter(|m| {
                if desktop {
                    m.version <= 13 || m.version == 15
                } else {
                    m.version <= 16
                }
            })
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    previous.run(&pool).await.unwrap();
    let owner = if desktop { "local" } else { "other" };
    if desktop {
        sqlx::query("INSERT INTO accounts(id,name,type,base_url,api_key_encrypted,status,priority,multiplier,total_requests,total_tokens,created_at,updated_at,provider,super_priority,monitor_average_duration_ms,notes) VALUES('history','history','openai','https://example.invalid','fake-key','disabled',7,0.21,19,321,'created','updated','openai',1,4567,'keep notes')").execute(&pool).await.unwrap();
    } else {
        sqlx::query("INSERT INTO users(id,username,password_hash,role,created_at,updated_at) VALUES('other','other','','user','old','old')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO accounts(user_id,id,name,type,base_url,api_key_encrypted,status,priority,multiplier,total_requests,total_tokens,created_at,updated_at,provider,super_priority,monitor_average_duration_ms,notes) VALUES('other','history','history','openai','https://example.invalid','fake-key','disabled',7,0.21,19,321,'created','updated','openai',1,4567,'keep notes')").execute(&pool).await.unwrap();
    }
    let prefix = if desktop { "" } else { "user_id," };
    let value = if desktop { "" } else { "'other'," };
    for (id, success, date) in [
        ("success", 1, "2026-11-28T01:00:00Z"),
        ("failure", 0, "2026-11-29T01:00:00Z"),
    ] {
        sqlx::query(&format!("INSERT INTO usage_records({prefix}id,trace_id,account_id,started_at,ended_at,stream,success,attempts,duration_ms,first_token_ms,input_tokens,cached_tokens,output_tokens,total_tokens,cache_rate,throughput) VALUES({value}?,?,'history',?,'2026-11-29T02:00:00Z',1,?,1,4000,1000,100,0,30,130,0,10)"))
            .bind(id).bind(id).bind(date).bind(success).execute(&pool).await.unwrap();
    }
    sqlx::query(&format!("INSERT INTO monitor_records({prefix}id,account_id,account_name,account_type,checked_at,duration_ms,success) VALUES({value}'probe','history','history','openai','2026-11-29T01:00:00Z',4567,1)")).execute(&pool).await.unwrap();
    sqlx::query(&format!("INSERT INTO multiplier_monitor_configs({prefix}id,account_id,platform_type,created_at,updated_at) VALUES({value}'config','history','sub2api','old','old')")).execute(&pool).await.unwrap();
    let before = guards(&pool).await;
    if desktop {
        // The desktop has already recorded 0017, so the Web migrator will skip it
        // after 0014 removes its account columns. Only 0018 can restore them.
        let desktop_current = Migrator {
            migrations: all
                .iter()
                .filter(|m| m.version <= 13 || m.version == 15 || m.version == 17)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
            ..Migrator::DEFAULT
        };
        desktop_current.run(&pool).await.unwrap();
        let snapshot: f64 = sqlx::query_scalar("SELECT recent_200_success_rate FROM accounts")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(snapshot, 0.5);
    }
    all.run(&pool).await.unwrap();
    if !desktop {
        let after = guards(&pool).await;
        // Every existing isolation trigger and index must retain its definition.
        for guard in &before {
            assert!(after.contains(guard), "lost guard: {}", guard.1);
        }
    }
    let account: (String,String,i64,f64,i64,i64,String,String,bool,Option<i64>,String) = sqlx::query_as("SELECT user_id,status,priority,multiplier,total_requests,total_tokens,created_at,updated_at,super_priority,monitor_average_duration_ms,notes FROM accounts WHERE id='history'").fetch_one(&pool).await.unwrap();
    assert_eq!(
        account,
        (
            owner.into(),
            "disabled".into(),
            7,
            0.21,
            19,
            321,
            "created".into(),
            "updated".into(),
            true,
            Some(4567),
            "keep notes".into()
        )
    );
    let metrics: (f64,f64,f64,f64,f64,i64) = sqlx::query_as("SELECT recent_200_success_rate,recent_200_avg_first_token_ms,recent_200_avg_duration_ms,recent_200_avg_cache_rate,recent_200_avg_throughput,recent_200_request_count FROM accounts").fetch_one(&pool).await.unwrap();
    assert_eq!(metrics, (0.5, 1000.0, 4000.0, 0.0, 10.0, 2));
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT user_id FROM monitor_records")
            .fetch_one(&pool)
            .await
            .unwrap(),
        owner
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT user_id FROM multiplier_monitor_configs")
            .fetch_one(&pool)
            .await
            .unwrap(),
        owner
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT SUM(total_tokens) FROM usage_records")
            .fetch_one(&pool)
            .await
            .unwrap(),
        260
    );
    let other = if desktop { "other" } else { "local" };
    if desktop {
        sqlx::query("INSERT INTO users(id,username,password_hash,role,created_at,updated_at) VALUES('other','other','','user','old','old')").execute(&pool).await.unwrap();
    }
    assert!(
        sqlx::query("UPDATE accounts SET user_id=? WHERE id='history'")
            .bind(other)
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(sqlx::query("INSERT INTO usage_records(user_id,id,trace_id,account_id,started_at,stream,success,attempts) VALUES(?,'forged','forged','history','old',0,0,1)").bind(other).execute(&pool).await.is_err());
    assert!(sqlx::query("INSERT INTO multiplier_monitor_configs(user_id,id,account_id,created_at,updated_at) VALUES(?,'forged','history','old','old')").bind(other).execute(&pool).await.is_err());
    let violations: Vec<(String, Option<i64>, String, i64)> =
        sqlx::query_as("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(violations.is_empty());
    // Reopening/rerunning migrations does not recompute authoritative persisted values.
    sqlx::query("UPDATE accounts SET recent_200_avg_throughput=123 WHERE id='history'")
        .execute(&pool)
        .await
        .unwrap();
    all.run(&pool).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, f64>("SELECT recent_200_avg_throughput FROM accounts")
            .fetch_one(&pool)
            .await
            .unwrap(),
        123.0
    );
}

#[tokio::test]
async fn desktop_with_recent_metrics_upgrades_to_web_without_losing_columns_or_accounts() {
    upgrade(true).await;
}

#[tokio::test]
async fn existing_web_upgrades_preserve_tenant_owners_config_and_all_isolation_guards() {
    upgrade(false).await;
}
