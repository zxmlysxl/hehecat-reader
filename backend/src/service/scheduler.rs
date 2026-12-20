//! 统一自动同步调度器
//! 
//! 同一个 10 分钟计时器驱动两个自动任务：
//! - 书源自动导入（autoImport）
//! - RSS 订阅源自动同步（rssAutoImport）
//! 两个任务各有自己的开关与执行时间配置（互不影响），只是共用同一个计时循环。

use std::time::Duration;

use crate::storage::Storage;

/// 启动统一调度器（进程内唯一计时器）
pub fn spawn_auto_sync_scheduler(storage: Storage) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10 * 60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let now = chrono::Local::now();
            crate::service::auto_import::run_scheduled_tick(&storage, &now).await;
            crate::service::rss_import::run_scheduled_tick(&storage, &now).await;
        }
    });
}
