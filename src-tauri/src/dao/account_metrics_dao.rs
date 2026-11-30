use crate::database::UserDb;
use crate::error::AppError;

pub async fn account_ids(pool: &UserDb) -> Result<Vec<String>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT id FROM accounts WHERE user_id=?")
            .bind(pool.user_id())
            .fetch_all(pool.raw())
            .await?,
    )
}

/// Aggregate and update in one statement: all fields share the same SQLite snapshot.
/// A deleted account is a harmless no-op. Never update configuration or dispatch fields.
pub async fn refresh(pool: &UserDb, account_id: &str) -> Result<(), AppError> {
    sqlx::query(include_str!("sql/account_recent_metrics.sql"))
        .bind(account_id)
        .bind(pool.user_id())
        .execute(pool.raw())
        .await?;
    Ok(())
}
