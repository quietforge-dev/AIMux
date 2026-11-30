use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions, SqlitePool};

async fn migrate_from(desktop_with_metrics: bool) {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let all = sqlx::migrate!("./migrations");
    let previous = Migrator {
        migrations: all
            .iter()
            .filter(|m| {
                if desktop_with_metrics {
                    m.version <= 13 || m.version == 15
                } else {
                    m.version <= 14
                }
            })
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    previous.run(&pool).await.unwrap();
    if desktop_with_metrics {
        sqlx::query("INSERT INTO usage_records(id,trace_id,started_at,ended_at,stream,success,attempts,input_tokens,cached_tokens,output_tokens,total_tokens,duration_ms,first_token_ms,cache_rate,throughput) VALUES('history','trace','2026-11-29T01:00:00Z','2026-11-29T02:00:00Z',1,1,1,100,85,100,200,4000,2000,0.85,50)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO daily_usage_statistics(stat_date,started_at,ended_at,input_tokens,cached_tokens,output_tokens,total_tokens,updated_at) VALUES('2026-11-29','2026-11-29T00:00:00Z','2026-11-30T00:00:00Z',100,85,100,200,'old')").execute(&pool).await.unwrap();
    } else {
        // Existing multi-user history must keep its owner, not be reassigned to local.
        sqlx::query("INSERT INTO users(id,username,password_hash,role,created_at,updated_at) VALUES('other','other','','user','old','old')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO usage_records(user_id,id,trace_id,started_at,ended_at,stream,success,attempts,input_tokens,cached_tokens,output_tokens,total_tokens,duration_ms,first_token_ms) VALUES('other','history','trace','2026-11-29T01:00:00Z','2026-11-29T02:00:00Z',1,1,1,100,85,100,200,4000,2000)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO daily_usage_statistics(user_id,stat_date,started_at,ended_at,input_tokens,cached_tokens,output_tokens,total_tokens,updated_at) VALUES('other','2026-11-29','2026-11-29T00:00:00Z','2026-11-30T00:00:00Z',100,85,100,200,'old')").execute(&pool).await.unwrap();
    }
    let guards_before = if desktop_with_metrics {
        Vec::new()
    } else {
        guards(&pool).await
    };
    all.run(&pool).await.unwrap();
    let owner = if desktop_with_metrics {
        "local"
    } else {
        "other"
    };
    let row: (String, Option<f64>, Option<f64>, i64, i64) = sqlx::query_as("SELECT user_id,cache_rate,throughput,input_tokens,total_tokens FROM usage_records WHERE id='history'").fetch_one(&pool).await.unwrap();
    assert_eq!(row, (owner.into(), Some(0.85), Some(50.0), 100, 200));
    let snapshot: (String, i64, i64) =
        sqlx::query_as("SELECT user_id,input_tokens,total_tokens FROM daily_usage_statistics")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(snapshot, (owner.into(), 100, 200));
    if !desktop_with_metrics {
        let after = guards(&pool).await;
        assert!(guards_before.iter().all(|guard| after.contains(guard)));
    }
    assert_eq!(guards(&pool).await.len(), 16); // Eleven indexes and five triggers.
    if desktop_with_metrics {
        sqlx::query("INSERT INTO users(id,username,password_hash,role,created_at,updated_at) VALUES('other','other','','user','old','old')").execute(&pool).await.unwrap();
    }
    let different = if owner == "local" { "other" } else { "local" };
    assert!(
        sqlx::query("UPDATE usage_records SET user_id=? WHERE id='history'")
            .bind(different)
            .execute(&pool)
            .await
            .is_err()
    );
    // Both archive-maintenance triggers must still run after rebuilding the table.
    sqlx::query("INSERT INTO usage_records(user_id,id,trace_id,started_at,ended_at,stream,success,attempts,input_tokens,total_tokens) VALUES(?,'late','late','2026-11-29T03:00:00Z','2026-11-29T04:00:00Z',0,1,1,10,10)").bind(owner).execute(&pool).await.unwrap();
    sqlx::query("UPDATE usage_records SET input_tokens=20,total_tokens=20 WHERE id='late'")
        .execute(&pool)
        .await
        .unwrap();
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT input_tokens,total_tokens FROM daily_usage_statistics WHERE user_id=?",
    )
    .bind(owner)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(totals, (120, 220));
    sqlx::query("UPDATE usage_records SET cache_rate=0.12,throughput=7 WHERE id='history'")
        .execute(&pool)
        .await
        .unwrap();
    all.run(&pool).await.unwrap();
    let persisted: (f64, f64) =
        sqlx::query_as("SELECT cache_rate,throughput FROM usage_records WHERE id='history'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(persisted, (0.12, 7.0));
}

async fn guards(pool: &SqlitePool) -> Vec<(String, String)> {
    sqlx::query_as("SELECT type,name FROM sqlite_master WHERE tbl_name='usage_records' AND type IN ('index','trigger') AND name NOT LIKE 'sqlite_%' ORDER BY type,name").fetch_all(pool).await.unwrap()
}

#[tokio::test]
async fn upgrades_existing_web_history_without_losing_owners_guards_or_archived_totals() {
    migrate_from(false).await;
}

#[tokio::test]
async fn upgrades_desktop_metrics_database_through_old_web_rebuild_and_preserves_metrics() {
    migrate_from(true).await;
}
