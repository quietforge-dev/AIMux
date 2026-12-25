use crate::database::UserDb;
use crate::service::monitor_cleanup_service;
use chrono::Local;
use tokio::time::{interval, Duration, MissedTickBehavior};

pub async fn run(pool: UserDb) {
    // 开发桌面和正式版共用数据库，热重载不触发启动补清。
    let mut completed = (cfg!(debug_assertions)
        && std::env::var("AIMUX_RUNTIME_MODE").as_deref() == Ok("development"))
    .then(|| Local::now().date_naive());
    let mut timer = interval(Duration::from_secs(60));
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        let now = Local::now();
        let today = now.date_naive();
        if completed == Some(today) {
            continue;
        }
        match monitor_cleanup_service::cleanup(&pool, now).await {
            Ok(deleted) => {
                completed = Some(today);
                tracing::info!(user_id=%pool.user_id(), deleted, "过期账号监控记录清理完成");
            }
            Err(error) => {
                tracing::error!(user_id=%pool.user_id(), %error, "账号监控记录清理失败，稍后重试")
            }
        }
    }
}
