use crate::database::UserDb;
use crate::{dao::monitor_dao, error::AppError, utils::time::utc_datetime_string};
use chrono::{DateTime, Duration, TimeZone, Utc};

const BATCH_SIZE: i64 = 1000;

pub async fn cleanup<T: TimeZone>(pool: &UserDb, now: DateTime<T>) -> Result<u64, AppError> {
    let cutoff = utc_datetime_string(now.with_timezone(&Utc) - Duration::days(7));
    let mut total = 0;
    loop {
        let deleted = monitor_dao::delete_before_batch(pool, &cutoff, BATCH_SIZE).await?;
        total += deleted;
        if deleted < BATCH_SIZE as u64 {
            return Ok(total);
        }
        // 每批独立提交，让网关写入有机会获得 SQLite 写锁。
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn batches_preserve_other_users_and_exact_boundary_and_newer_records() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO users(id,username,password_hash,role,created_at,updated_at)
            SELECT 'other','other','','user',created_at,updated_at FROM users WHERE id='local'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let db = UserDb::new(pool.clone(), "local".to_string());
        let now = DateTime::parse_from_rfc3339("2026-12-14T00:00:00+08:00").unwrap();
        sqlx::query(
            "WITH RECURSIVE seq(n) AS (
                SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n < ?
            )
            INSERT INTO monitor_records(user_id,id,account_id,account_name,account_type,checked_at,success)
            SELECT 'local',n,'a','test','openai','2026-12-06T15:59:59Z',n%2 FROM seq
            UNION ALL SELECT 'local','boundary','a','test','openai','2026-12-06T16:00:00Z',1
            UNION ALL SELECT 'local','new','b','test','openai','2026-12-06T16:00:01Z',0
            UNION ALL SELECT 'other','old','c','test','openai','2026-12-01T00:00:00Z',1",
        )
        .bind(BATCH_SIZE + 1)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(cleanup(&db, now).await.unwrap(), BATCH_SIZE as u64 + 1);
        assert_eq!(cleanup(&db, now).await.unwrap(), 0);
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM monitor_records ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(ids, ["boundary", "new", "old"]);
        let other = UserDb::new(pool, "other".to_string());
        assert_eq!(cleanup(&other, now).await.unwrap(), 1);
    }
}
