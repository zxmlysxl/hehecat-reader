//! RSS 订阅源自动同步（与书源自动导入同构）
//!
//! 流程：列表页（源仓库「订阅源合集」）→ 扫描条目 id → 详情页 → json 订阅地址 →
//! 抓 JSON（阅读3.0 RSS 源数组）→ 批量入库。定时调度与手动触发均走这里。

use anyhow::Result;
use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::RssSource;
use crate::storage::Storage;

/// 用户配置键（user_config.ns）
pub const CFG_KEY: &str = "rssAutoImport";

/// 默认列表页（源仓库「订阅源合集」）
pub const DEFAULT_LIST_URL: &str = "https://www.yck2027.vip/yuedu/rsss/index.html";

/// 单次最多扫描的列表页数
const MAX_LIST_PAGES: usize = 3;

/// 列表页条目 id 正则：/yuedu/rsss/content/id/<id>.html
const LIST_ID_RE: &str = r"content/id/(\d+)\.html";

/// 详情页 json 地址正则
const DETAIL_JSON_RE: &str = r#"(https?://[^"'\s<>]+/json/(?:id/)?\d+\.json)"#;

/// 调度类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleType {
    Daily,
    Weekly,
}

impl Default for ScheduleType {
    fn default() -> Self {
        ScheduleType::Daily
    }
}

/// 自动同步配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RssAutoImportConfig {
    pub enabled: bool,
    pub schedule_type: ScheduleType,
    pub daily_time: String,
    pub weekly_days: Vec<u8>,
    pub list_url: String,
    pub last_id: i64,
    pub last_run_at: i64,
    pub last_result: String,
    pub last_imported_count: usize,
    pub task_state: String,
    pub task_progress: String,
}

impl Default for RssAutoImportConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            schedule_type: ScheduleType::Daily,
            daily_time: "03:30".to_string(),
            weekly_days: vec![0],
            list_url: DEFAULT_LIST_URL.to_string(),
            last_id: 0,
            last_run_at: 0,
            last_result: String::new(),
            last_imported_count: 0,
            task_state: String::new(),
            task_progress: String::new(),
        }
    }
}

/// 单次执行结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub scanned: usize,
    pub imported_entries: usize,
    pub imported_sources: usize,
    pub last_id: i64,
    pub details: Vec<String>,
}

/// 读取配置
pub async fn load_config(storage: &Storage, ns: &str) -> RssAutoImportConfig {
    match storage.get_user_config(ns, CFG_KEY).await {
        Ok(Some(raw)) => serde_json::from_str(&raw).unwrap_or_default(),
        _ => RssAutoImportConfig::default(),
    }
}

/// 保存配置
pub async fn save_config(
    storage: &Storage,
    ns: &str,
    cfg: &RssAutoImportConfig,
) -> Result<()> {
    let raw = serde_json::to_string(cfg)?;
    storage.save_user_config(ns, CFG_KEY, &raw).await
}

/// 抓取列表页 → 条目 id（升序去重）
async fn scan_entry_ids(list_url: &str) -> Result<Vec<i64>> {
    let headers: HashMap<String, String> = HashMap::new();
    let mut ids: Vec<i64> = Vec::new();
    let re = crate::util::regex::Regex::new(LIST_ID_RE)
        .map_err(|e| anyhow::anyhow!("列表页正则无效: {e}"))?;

    for page in 1..=MAX_LIST_PAGES {
        let url = if page == 1 {
            list_url.to_string()
        } else {
            let sep = if list_url.contains('?') { '&' } else { '?' };
            format!("{list_url}{sep}page={page}")
        };
        let resp = match crate::service::crawler::fetch(&url, &headers, 30, "GET", None, None, None)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                if page == 1 {
                    return Err(anyhow::anyhow!("抓取列表页失败: {e:#}"));
                }
                break;
            }
        };
        let body: String = resp.body;
        let mut found = 0usize;
        for cap in re.captures_iter(&body) {
            if let Some(m) = cap.get(1) {
                if let Ok(id) = m.as_str().parse::<i64>() {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                    found += 1;
                }
            }
        }
        if found == 0 {
            break;
        }
    }
    ids.sort_unstable();
    Ok(ids)
}

/// 由列表页地址推导合集详情页地址
pub fn derive_detail_url(list_url: &str, id: i64) -> String {
    let base = list_url.split('?').next().unwrap_or(list_url);
    let base = base.trim_end_matches('/');
    if let Some(idx) = base.rfind("/index.html") {
        format!("{}/content/id/{id}.html", &base[..idx])
    } else {
        format!("{base}/content/id/{id}.html")
    }
}

/// 详情页 → json 订阅地址
async fn resolve_json_url(detail_url: &str) -> Result<String> {
    let headers: HashMap<String, String> = HashMap::new();
    let resp = crate::service::crawler::fetch(detail_url, &headers, 30, "GET", None, None, None)
        .await
        .map_err(|e| anyhow::anyhow!("抓取详情页失败: {e:#}"))?;
    let re = crate::util::regex::Regex::new(DETAIL_JSON_RE)
        .map_err(|e| anyhow::anyhow!("详情页正则无效: {e}"))?;
    let body: String = resp.body;
    let found = re
        .captures_iter(&body)
        .next()
        .and_then(|cap| cap.get(1).map(|m| m.as_str().to_string()))
        .filter(|s| !s.is_empty());
    match found {
        Some(url) => Ok(url),
        None => Err(anyhow::anyhow!("详情页未找到 json 地址")),
    }
}

/// 抓取并解析订阅源 JSON（阅读3.0 RSS 源数组；单对象也兼容）
pub async fn fetch_rss_sources(json_url: &str) -> Result<Vec<RssSource>> {
    let headers: HashMap<String, String> = HashMap::new();
    let resp = crate::service::crawler::fetch(json_url, &headers, 60, "GET", None, None, None)
        .await
        .map_err(|e| anyhow::anyhow!("抓取订阅源失败: {e:#}"))?;
    let body = resp.body;
    let raw: serde_json::Value = serde_json::from_str(&body)
        .map_err(|e| anyhow::anyhow!("订阅源 JSON 解析失败: {e}"))?;
    let list = match raw {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(o) => {
            // 兼容 { "sources": [...] } 之类包装
            let inner = o
                .get("sources")
                .or_else(|| o.get("list"))
                .or_else(|| o.get("data"))
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            inner
        }
        _ => vec![],
    };
    let mut out = Vec::new();
    for item in list {
        if !item.is_object() {
            continue;
        }
        let raw_json = item.to_string();
        let mut src: RssSource = match serde_json::from_value(item) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if src.source_url.trim().is_empty() {
            continue;
        }
        if src.source_name.trim().is_empty() {
            src.source_name = src.source_url.clone();
        }
        // 阅读3.0 的 enabled 缺省为 true
        if !raw_json.contains("\"enabled\"") {
            src.enabled = true;
        }
        src.raw_json = Some(raw_json);
        out.push(src);
    }
    Ok(out)
}

/// 执行一次自动同步
pub async fn run_once(
    storage: &Storage,
    ns: &str,
    cfg: &mut RssAutoImportConfig,
) -> Result<RunResult> {
    let ids = scan_entry_ids(&cfg.list_url).await?;
    let pending: Vec<i64> = ids.iter().copied().filter(|id| *id > cfg.last_id).collect();
    let mut details = Vec::new();
    let mut imported_entries = 0usize;
    let mut imported_sources = 0usize;

    let total_pending = pending.len();
    for (idx, id) in pending.iter().copied().enumerate() {
        cfg.task_progress = format!("正在处理合集 #{id}（{}/{}）…", idx + 1, total_pending);
        let _ = save_config(storage, ns, cfg).await;
        let detail_url = derive_detail_url(&cfg.list_url, id);
        let json_url = match resolve_json_url(&detail_url).await {
            Ok(u) => u,
            Err(e) => {
                details.push(format!("#{id} 详情页解析失败: {e:#}"));
                continue;
            }
        };
        let sources = match fetch_rss_sources(&json_url).await {
            Ok(s) => s,
            Err(e) => {
                details.push(format!("#{id} 订阅源抓取失败: {e:#}"));
                continue;
            }
        };
        let (inserted, updated) = storage.save_rss_sources_counted(ns, &sources).await?;
        imported_entries += 1;
        imported_sources += inserted;
        details.push(format!(
            "#{id} {} 条（新增 {} / 更新 {}）",
            sources.len(),
            inserted,
            updated
        ));
        cfg.last_id = cfg.last_id.max(id);
    }

    cfg.last_run_at = chrono::Utc::now().timestamp_millis();
    cfg.last_imported_count = imported_sources;
    cfg.last_result = if details.is_empty() {
        "无新增条目".to_string()
    } else {
        details.join("；")
    };
    let _ = save_config(storage, ns, cfg).await;

    Ok(RunResult {
        scanned: ids.len(),
        imported_entries,
        imported_sources,
        last_id: cfg.last_id,
        details,
    })
}

/// 判断当前时刻是否应触发
fn should_run_at(
    cfg: &RssAutoImportConfig,
    now: &chrono::DateTime<chrono::Local>,
) -> bool {
    let (h, m) = parse_hm(&cfg.daily_time);
    let now_h = now.format("%H").to_string().parse::<u32>().unwrap_or(0);
    let now_m = now.format("%M").to_string().parse::<u32>().unwrap_or(0);
    if now_h != h || now_m < m || now_m >= m + 10 {
        return false;
    }
    if cfg.schedule_type == ScheduleType::Weekly {
        let weekday = now.format("%u").to_string().parse::<u8>().unwrap_or(0).saturating_sub(1);
        if !cfg.weekly_days.iter().any(|d| *d == weekday) {
            return false;
        }
    }
    if cfg.last_run_at > 0 {
        let now_date = now.format("%Y-%m-%d").to_string();
        let last_date: chrono::DateTime<chrono::Local> =
            chrono::DateTime::from(chrono::TimeZone::timestamp_millis(&chrono::Local, cfg.last_run_at));
        if last_date.format("%Y-%m-%d").to_string() == now_date {
            return false;
        }
    }
    true
}

fn parse_hm(s: &str) -> (u32, u32) {
    let parts: Vec<&str> = s.split(':').collect();
    let h = parts.get(0).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    let m = parts.get(1).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    (h, m)
}

/// 启动定时任务：每 10 分钟检查一次各命名空间配置，到期则执行
pub fn spawn_rss_auto_import_job(storage: Storage) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10 * 60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let now = chrono::Local::now();
            let namespaces = storage.schedule_namespaces().await;
            for ns in namespaces {
                let mut cfg = load_config(&storage, &ns).await;
                if !cfg.enabled {
                    continue;
                }
                if !should_run_at(&cfg, &now) {
                    continue;
                }
                match run_once(&storage, &ns, &mut cfg).await {
                    Ok(r) => {
                        tracing::info!(
                            "自动同步 RSS 源 [{}]: 导入 {} 条（新增 {} 源）",
                            ns,
                            r.imported_entries,
                            r.imported_sources
                        );
                    }
                    Err(e) => {
                        cfg.last_run_at = chrono::Utc::now().timestamp_millis();
                        cfg.last_result = format!("失败: {e:#}");
                        let _ = save_config(&storage, &ns, &cfg).await;
                        tracing::warn!("自动同步 RSS 源 [{ns}] 失败: {e:#}");
                    }
                }
            }
        }
    });
}

/// 正在跑后台任务的命名空间
static RUNNING: std::sync::OnceLock<parking_lot::Mutex<std::collections::HashSet<String>>> =
    std::sync::OnceLock::new();

fn running_set() -> &'static parking_lot::Mutex<std::collections::HashSet<String>> {
    RUNNING.get_or_init(|| parking_lot::Mutex::new(std::collections::HashSet::new()))
}

/// 查询某命名空间是否正在跑后台同步
pub fn is_running(ns: &str) -> bool {
    running_set().lock().contains(ns)
}

/// 后台分批同步：立即返回，进度写入 cfg
pub fn spawn_background_import(storage: Storage, ns: String, force_full: bool) -> bool {
    {
        let mut set = running_set().lock();
        if set.contains(&ns) {
            return false;
        }
        set.insert(ns.clone());
    }
    tokio::spawn(async move {
        let mut cfg = load_config(&storage, &ns).await;
        if force_full {
            cfg.last_id = 0;
        }
        cfg.task_state = "running".to_string();
        cfg.task_progress = "正在扫描列表页…".to_string();
        let _ = save_config(&storage, &ns, &cfg).await;

        match run_once(&storage, &ns, &mut cfg).await {
            Ok(r) => {
                cfg.task_state = "done".to_string();
                cfg.task_progress = format!("完成：{} 个合集 / {} 个源", r.imported_entries, r.imported_sources);
                let _ = save_config(&storage, &ns, &cfg).await;
            }
            Err(e) => {
                cfg.task_state = "error".to_string();
                cfg.task_progress = format!("失败: {e:#}");
                let _ = save_config(&storage, &ns, &cfg).await;
            }
        }
        running_set().lock().remove(&ns);
    });
    true
}
