use crate::database::UserDb;
use crate::{error::AppError, model::usage_record::UsageRecord};

struct UsageFilter<'a> {
    user_id: &'a str,
    account_name: Option<&'a str>,
    model: Option<&'a str>,
    kind: Option<&'a str>,
    success: Option<bool>,
    started_after: Option<&'a str>,
    started_before: Option<&'a str>,
    reasoning_effort: Option<&'a str>,
}

impl<'a> UsageFilter<'a> {
    fn where_clause(&self) -> (String, Vec<String>) {
        let mut where_sql = String::from(" WHERE user_id=?");
        let mut values = vec![self.user_id.to_owned()];
        if let Some(value) = self.account_name {
            where_sql.push_str(" AND account_name LIKE ? ESCAPE '\\'");
            values.push(format!("%{}%", escape_like_pattern(value)));
        }
        if let Some(value) = self.model {
            where_sql.push_str(" AND model=?");
            values.push(value.into());
        }
        if let Some(value) = self.reasoning_effort {
            if value == "__nonempty__" {
                where_sql.push_str(" AND reasoning_effort IS NOT NULL AND TRIM(reasoning_effort, char(9) || char(10) || char(13) || ' ') <> ''");
            } else {
                where_sql.push_str(" AND reasoning_effort=?");
                values.push(value.into());
            }
        }
        if let Some(value) = self.kind {
            where_sql.push_str(" AND account_type=?");
            values.push(value.into());
        }
        if let Some(value) = self.success {
            where_sql.push_str(" AND success=?");
            values.push((value as i32).to_string());
        }
        if let Some(value) = self.started_after {
            where_sql.push_str(" AND started_at>=?");
            values.push(value.into());
        }
        if let Some(value) = self.started_before {
            where_sql.push_str(" AND started_at<=?");
            values.push(value.into());
        }
        (where_sql, values)
    }
}

fn escape_like_pattern(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub async fn create(pool: &UserDb, r: &UsageRecord) -> Result<(), AppError> {
    sqlx::query("INSERT INTO usage_records(user_id,id,trace_id,started_at,ended_at,duration_ms,first_token_ms,account_id,account_name,account_type,model,reasoning_effort,endpoint,stream,success,status_code,error_code,error_message,input_tokens,output_tokens,total_tokens,cached_tokens,client_ip,attempts,cache_rate,throughput) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26)").bind(pool.user_id()).bind(&r.id).bind(&r.trace_id).bind(&r.started_at).bind(&r.ended_at).bind(r.duration_ms).bind(r.first_token_ms).bind(&r.account_id).bind(&r.account_name).bind(&r.account_type).bind(&r.model).bind(&r.reasoning_effort).bind(&r.endpoint).bind(r.stream).bind(r.success).bind(r.status_code).bind(&r.error_code).bind(&r.error_message).bind(r.input_tokens).bind(r.output_tokens).bind(r.total_tokens).bind(r.cached_tokens).bind(&r.client_ip).bind(r.attempts).bind(r.cache_rate).bind(r.throughput).execute(pool.raw()).await?;
    Ok(())
}

pub async fn finish_stream(
    pool: &UserDb,
    id: &str,
    ended_at: &str,
    duration_ms: i64,
    first_token_ms: Option<i64>,
    success: bool,
    status_code: Option<i64>,
    error_code: Option<&str>,
    error_message: Option<&str>,
    tokens: (Option<i64>, Option<i64>, Option<i64>, Option<i64>),
    cache_rate: Option<f64>,
    throughput: Option<f64>,
) -> Result<Option<String>, AppError> {
    let (input, output, total, cached) = tokens;
    let row = sqlx::query_as::<_, (Option<String>,)>("UPDATE usage_records SET ended_at=?2,duration_ms=?3,first_token_ms=?4,success=?5,status_code=?6,error_code=?7,error_message=?8,input_tokens=?9,output_tokens=?10,total_tokens=?11,cached_tokens=?12,cache_rate=?13,throughput=?14 WHERE user_id=?1 AND id=?15 RETURNING account_id").bind(pool.user_id())
        .bind(ended_at)
        .bind(duration_ms)
        .bind(first_token_ms)
        .bind(success)
        .bind(status_code)
        .bind(error_code)
        .bind(error_message)
        .bind(input)
        .bind(output)
        .bind(total)
        .bind(cached)
        .bind(cache_rate)
        .bind(throughput)
        .bind(id)
        .fetch_optional(pool.raw())
        .await?;
    row.map(|row| row.0)
        .ok_or_else(|| AppError::Internal("流式使用记录结束更新异常，记录不存在".into()))
}
pub async fn list(
    pool: &UserDb,
    offset: i64,
    limit: i64,
    account_name: Option<&str>,
    model: Option<&str>,
    kind: Option<&str>,
    success: Option<bool>,
    started_after: Option<&str>,
    started_before: Option<&str>,
    reasoning_effort: Option<&str>,
) -> Result<(Vec<UsageRecord>, i64), AppError> {
    let filter = UsageFilter {
        user_id: pool.user_id(),
        account_name,
        model,
        kind,
        success,
        started_after,
        started_before,
        reasoning_effort,
    };
    let (where_sql, values) = filter.where_clause();
    let q = format!(
        "SELECT * FROM usage_records{} ORDER BY started_at DESC,id DESC LIMIT ? OFFSET ?",
        where_sql
    );
    let mut query = sqlx::query_as::<_, UsageRecord>(&q);
    for value in &values {
        query = query.bind(value);
    }
    let rows = query.bind(limit).bind(offset).fetch_all(pool.raw()).await?;
    let cq = format!("SELECT COUNT(*) FROM usage_records{}", where_sql);
    let mut count = sqlx::query_scalar::<_, i64>(&cq);
    for value in &values {
        count = count.bind(value);
    }
    Ok((rows, count.fetch_one(pool.raw()).await?))
}
pub async fn get(pool: &UserDb, id: &str) -> Result<Option<UsageRecord>, AppError> {
    Ok(
        sqlx::query_as::<_, UsageRecord>("SELECT * FROM usage_records WHERE user_id=?1 AND id=?2")
            .bind(pool.user_id())
            .bind(id)
            .fetch_optional(pool.raw())
            .await?,
    )
}

pub async fn cache_rate_distribution(
    pool: &UserDb,
    account_id: &str,
    days: Option<i64>,
) -> Result<[i64; 4], AppError> {
    let query = sqlx::query_as::<_, (i64, i64, i64, i64)>(
        "SELECT
            COALESCE(SUM(CASE WHEN cache_rate < 0.80 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN cache_rate >= 0.80 AND cache_rate < 0.90 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN cache_rate >= 0.90 AND cache_rate < 0.95 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN cache_rate >= 0.95 THEN 1 ELSE 0 END), 0)
         FROM usage_records
         WHERE user_id=? AND account_id=? AND stream=1 AND success=1 AND input_tokens > 6000
           AND cache_rate IS NOT NULL AND cache_rate >= 0 AND cache_rate <= 1
           AND (? IS NULL OR started_at >= datetime('now', '-' || ? || ' days'))",
    )
    .bind(pool.user_id())
    .bind(account_id)
    .bind(days)
    .bind(days);
    let row = query.fetch_one(pool.raw()).await?;
    Ok([row.0, row.1, row.2, row.3])
}
pub async fn summary(
    pool: &UserDb,
    account_name: Option<&str>,
    model: Option<&str>,
    kind: Option<&str>,
    success: Option<bool>,
    started_after: Option<&str>,
    started_before: Option<&str>,
    reasoning_effort: Option<&str>,
) -> Result<(i64, i64, f64, i64), AppError> {
    let filter = UsageFilter {
        user_id: pool.user_id(),
        account_name,
        model,
        kind,
        success,
        started_after,
        started_before,
        reasoning_effort,
    };
    let (where_sql, values) = filter.where_clause();
    let sql = format!(
        "SELECT COUNT(*),COALESCE(SUM(success),0),COALESCE(AVG(duration_ms),0.0),COALESCE(SUM(total_tokens),0) FROM usage_records{}",
        where_sql
    );
    let mut query = sqlx::query_as::<_, (i64, i64, f64, i64)>(&sql);
    for value in values {
        query = query.bind(value);
    }
    Ok(query.fetch_one(pool.raw()).await?)
}
pub async fn token_totals(
    pool: &UserDb,
    started_after: Option<&str>,
    started_before: Option<&str>,
) -> Result<(i64, i64, i64, i64), AppError> {
    let mut sql = String::from(
        "SELECT COALESCE(SUM(input_tokens),0),COALESCE(SUM(output_tokens),0),COALESCE(SUM(cached_tokens),0),COALESCE(SUM(total_tokens),0) FROM usage_records WHERE user_id=?",
    );
    let mut values = Vec::new();
    if let Some(value) = started_after {
        sql.push_str(" AND started_at >= ?");
        values.push(value);
    }
    if let Some(value) = started_before {
        sql.push_str(" AND started_at < ?");
        values.push(value);
    }
    let mut query = sqlx::query_as::<_, (i64, i64, i64, i64)>(&sql).bind(pool.user_id());
    for value in values {
        query = query.bind(value);
    }
    Ok(query.fetch_one(pool.raw()).await?)
}
pub async fn token_totals_by_account(
    pool: &UserDb,
    started_after: &str,
    started_before: &str,
) -> Result<Vec<(String, i64, i64, i64, i64)>, AppError> {
    Ok(sqlx::query_as::<_, (String, i64, i64, i64, i64)>(
        r#"
            SELECT account_id,
                   COALESCE(SUM(input_tokens), 0),
                   COALESCE(SUM(output_tokens), 0),
                   COALESCE(SUM(cached_tokens), 0),
                   COALESCE(SUM(total_tokens), 0)
            FROM usage_records
            WHERE user_id=?1 AND started_at >= ?2 AND started_at < ?3 AND account_id IS NOT NULL
            GROUP BY account_id
        "#,
    )
    .bind(pool.user_id())
    .bind(started_after)
    .bind(started_before)
    .fetch_all(pool.raw())
    .await?)
}
pub async fn cleanup(pool: &UserDb, cutoff: &str) -> Result<i64, AppError> {
    let r = sqlx::query("DELETE FROM usage_records WHERE user_id=?1 AND started_at < ?2 AND NOT(stream=1 AND ended_at IS NULL) AND EXISTS (SELECT 1 FROM daily_usage_statistics d WHERE d.user_id=usage_records.user_id AND usage_records.started_at>=d.started_at AND usage_records.started_at<d.ended_at)").bind(pool.user_id())
        .bind(cutoff)
        .execute(pool.raw())
        .await?;
    Ok(r.rows_affected() as i64)
}

pub async fn fail_unfinished_streams(pool: &UserDb, ended_at: &str) -> Result<i64, AppError> {
    let result = sqlx::query(
        "UPDATE usage_records SET ended_at=?2,duration_ms=CAST((julianday(?3) - julianday(started_at))*86400000 AS INTEGER),success=0,cache_rate=NULL,throughput=NULL,status_code=504,error_code='stream_interrupted',error_message='流式请求因网关重启中断' WHERE user_id=?1 AND stream=1 AND ended_at IS NULL",
    ).bind(pool.user_id())
    .bind(ended_at)
    .bind(ended_at)
    .execute(pool.raw())
    .await?;
    Ok(result.rows_affected() as i64)
}
