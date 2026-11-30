use crate::error::AppError;
use sqlx::SqlitePool;

pub async fn account_ids(pool: &SqlitePool) -> Result<Vec<String>, AppError> {
    Ok(sqlx::query_scalar("SELECT id FROM accounts")
        .fetch_all(pool)
        .await?)
}

/// Aggregate and update in one statement: all fields share the same SQLite snapshot.
/// A deleted account is a harmless no-op. Never update configuration or dispatch fields.
pub async fn refresh(pool: &SqlitePool, account_id: &str) -> Result<(), AppError> {
    sqlx::query(include_str!("sql/account_recent_metrics.sql"))
        .bind(account_id)
        .execute(pool)
        .await?;
    Ok(())
}
