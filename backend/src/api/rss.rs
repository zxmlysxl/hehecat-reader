//! RSS 订阅源 API
//!
//! - /reader3/getRssSources       源列表
//! - /reader3/saveRssSource       保存单个源
//! - /reader3/deleteRssSource     删除源
//! - /reader3/importRssSources    批量导入（JSON 数组）
//! - /reader3/saveFromRemoteRssSource  远程 JSON 订阅导入
//! - /reader3/getRssArticles      拉取文章列表
//! - /reader3/getRssArticleContent 拉取文章正文
//! - /reader3/rssAutoImportPreview / rssAutoImportConfig / rssAutoImportRun  自动同步

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;

use serde_json::{json, Value};

use super::auth::{check_manager_auth, resolve_namespace};
use super::router::{AppState, ReturnData};

/// 源列表
pub async fn get_rss_sources(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    _body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    match state.storage.get_rss_sources(&namespace).await {
        Ok(list) => Json(ReturnData::ok(serde_json::to_value(list).unwrap_or_default())).into_response(),
        Err(e) => Json(ReturnData::err(&format!("读取失败: {e:#}"))).into_response(),
    }
}

/// 保存单个源
pub async fn save_rss_source(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let Some(obj) = body_json.as_ref().and_then(|v| v.get("source")) else {
        return Json(ReturnData::err("参数错误")).into_response();
    };
    let src: crate::model::RssSource = match serde_json::from_value(obj.clone()) {
        Ok(s) => s,
        Err(e) => return Json(ReturnData::err(&format!("参数错误: {e}"))).into_response(),
    };
    if src.source_url.trim().is_empty() {
        return Json(ReturnData::err("sourceUrl 不能为空")).into_response();
    }
    if let Err(e) = state.storage.save_rss_source(&namespace, &src).await {
        return Json(ReturnData::err(&format!("保存失败: {e:#}"))).into_response();
    }
    Json(ReturnData::ok(json!({ "sourceUrl": src.source_url }))).into_response()
}

/// 删除源
pub async fn delete_rss_source(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let url = body_json
        .as_ref()
        .and_then(|v| v.get("sourceUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if url.is_empty() {
        return Json(ReturnData::err("参数错误")).into_response();
    }
    match state.storage.delete_rss_source(&namespace, &url).await {
        Ok(n) => Json(ReturnData::ok(json!({ "deleted": n }))).into_response(),
        Err(e) => Json(ReturnData::err(&format!("删除失败: {e:#}"))).into_response(),
    }
}

/// 批量导入（body: { sources: [...] } 或直接数组）
pub async fn import_rss_sources(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let list = match &body_json {
        Some(Value::Array(a)) => a.clone(),
        Some(v) => v
            .get("sources")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default(),
        None => vec![],
    };
    if list.is_empty() {
        return Json(ReturnData::err("没有可导入的订阅源")).into_response();
    }
    let mut sources = Vec::new();
    for item in list {
        if !item.is_object() {
            continue;
        }
        let raw_json = item.to_string();
        let Ok(mut src) = serde_json::from_value::<crate::model::RssSource>(item) else {
            continue;
        };
        if src.source_url.trim().is_empty() {
            continue;
        }
        if src.source_name.trim().is_empty() {
            src.source_name = src.source_url.clone();
        }
        if !raw_json.contains("\"enabled\"") {
            src.enabled = true;
        }
        src.raw_json = Some(raw_json);
        sources.push(src);
    }
    match state
        .storage
        .save_rss_sources_counted(&namespace, &sources)
        .await
    {
        Ok((inserted, updated)) => Json(ReturnData::ok(json!({
            "inserted": inserted,
            "updated": updated,
            "total": sources.len(),
        })))
        .into_response(),
        Err(e) => Json(ReturnData::err(&format!("导入失败: {e:#}"))).into_response(),
    }
}

/// 远程 JSON 订阅导入（body: { url }）
pub async fn save_from_remote_rss_source(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let url = body_json
        .as_ref()
        .and_then(|v| v.get("url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if !url.starts_with("http") {
        return Json(ReturnData::err("订阅地址必须以 http 开头")).into_response();
    }
    match crate::service::rss_import::fetch_rss_sources(&url).await {
        Ok(sources) => {
            if sources.is_empty() {
                return Json(ReturnData::err("未解析到订阅源")).into_response();
            }
            match state
                .storage
                .save_rss_sources_counted(&namespace, &sources)
                .await
            {
                Ok((inserted, updated)) => Json(ReturnData::ok(json!({
                    "inserted": inserted,
                    "updated": updated,
                    "total": sources.len(),
                })))
                .into_response(),
                Err(e) => Json(ReturnData::err(&format!("保存失败: {e:#}"))).into_response(),
            }
        }
        Err(e) => Json(ReturnData::err(&format!("抓取失败: {e:#}"))).into_response(),
    }
}

/// 拉取文章列表（body: { sourceUrl }）
pub async fn get_rss_articles(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let source_url = body_json
        .as_ref()
        .and_then(|v| v.get("sourceUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if source_url.is_empty() {
        return Json(ReturnData::err("参数错误")).into_response();
    }
    let src = match state.storage.get_rss_source(&namespace, &source_url).await {
        Ok(Some(s)) => s,
        Ok(None) => return Json(ReturnData::err("订阅源不存在")).into_response(),
        Err(e) => return Json(ReturnData::err(&format!("读取失败: {e:#}"))).into_response(),
    };
    match crate::service::rss::fetch_articles(&namespace, &src).await {
        Ok(list) => Json(ReturnData::ok(serde_json::to_value(list).unwrap_or_default())).into_response(),
        Err(e) => Json(ReturnData::err(&format!("拉取失败: {e:#}"))).into_response(),
    }
}

/// 拉取文章正文（body: { sourceUrl, link, title, description, content }）
pub async fn get_rss_article_content(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    let source_url = body_json
        .as_ref()
        .and_then(|v| v.get("sourceUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if source_url.is_empty() {
        return Json(ReturnData::err("参数错误")).into_response();
    }
    let src = match state.storage.get_rss_source(&namespace, &source_url).await {
        Ok(Some(s)) => s,
        Ok(None) => return Json(ReturnData::err("订阅源不存在")).into_response(),
        Err(e) => return Json(ReturnData::err(&format!("读取失败: {e:#}"))).into_response(),
    };
    let article = crate::model::RssArticle {
        title: body_json
            .as_ref()
            .and_then(|v| v.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        link: body_json
            .as_ref()
            .and_then(|v| v.get("link"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        image: String::new(),
        pub_date: String::new(),
        description: body_json
            .as_ref()
            .and_then(|v| v.get("description"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        content: body_json
            .as_ref()
            .and_then(|v| v.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        source_url: source_url.clone(),
        source_name: src.source_name.clone(),
    };
    match crate::service::rss::fetch_article_content(&namespace, &src, &article).await {
        Ok(html) => Json(ReturnData::ok(json!({ "content": html }))).into_response(),
        Err(e) => Json(ReturnData::err(&format!("抓取正文失败: {e:#}"))).into_response(),
    }
}

// ---------------- 自动同步 ----------------

fn config_payload(
    cfg: &crate::service::rss_import::RssAutoImportConfig,
    namespace: &str,
) -> Value {
    json!({
        "listUrl": cfg.list_url,
        "lastId": cfg.last_id,
        "enabled": cfg.enabled,
        "scheduleType": match cfg.schedule_type {
            crate::service::rss_import::ScheduleType::Daily => "daily",
            crate::service::rss_import::ScheduleType::Weekly => "weekly",
        },
        "dailyTime": cfg.daily_time,
        "weeklyDays": cfg.weekly_days,
        "lastRunAt": cfg.last_run_at,
        "lastResult": cfg.last_result,
        "lastImportedCount": cfg.last_imported_count,
        "taskState": cfg.task_state,
        "taskProgress": cfg.task_progress,
        "running": crate::service::rss_import::is_running(namespace),
        "serverTime": chrono::Utc::now().timestamp_millis(),
    })
}

/// 读取自动同步配置
pub async fn rss_auto_import_preview(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    _body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    if let Err(ret) = check_manager_auth(&state, &params, &headers, None).await {
        return Json(ret).into_response();
    }
    let cfg = crate::service::rss_import::load_config(&state.storage, &namespace).await;
    Json(ReturnData::ok(config_payload(&cfg, &namespace))).into_response()
}

/// 保存自动同步配置
pub async fn rss_auto_import_save_config(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    if let Err(ret) = check_manager_auth(&state, &params, &headers, body_json.as_ref()).await {
        return Json(ret).into_response();
    }
    let mut cfg = crate::service::rss_import::load_config(&state.storage, &namespace).await;
    if let Some(bj) = body_json.as_ref() {
        if let Some(v) = bj.get("enabled").and_then(|v| v.as_bool()) {
            cfg.enabled = v;
        }
        if let Some(v) = bj.get("scheduleType").and_then(|v| v.as_str()) {
            cfg.schedule_type = match v {
                "weekly" => crate::service::rss_import::ScheduleType::Weekly,
                _ => crate::service::rss_import::ScheduleType::Daily,
            };
        }
        if let Some(v) = bj.get("dailyTime").and_then(|v| v.as_str()) {
            let parts: Vec<&str> = v.split(':').collect();
            let h = parts.get(0).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
            let m = parts.get(1).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
            if h > 23 || m > 59 {
                return Json(ReturnData::err("时间格式无效（应为 HH:MM）")).into_response();
            }
            cfg.daily_time = v.to_string();
        }
        if let Some(v) = bj.get("weeklyDays").and_then(|v| v.as_array()) {
            cfg.weekly_days =
                v.iter().filter_map(|d| d.as_u64()).filter(|d| *d <= 6).map(|d| d as u8).collect();
        }
        if let Some(v) = bj.get("listUrl").and_then(|v| v.as_str()) {
            let trimmed = v.trim();
            if trimmed.is_empty() || !trimmed.starts_with("http") {
                return Json(ReturnData::err("列表页地址必须以 http 开头")).into_response();
            }
            cfg.list_url = trimmed.to_string();
        }
    }
    if let Err(e) = crate::service::rss_import::save_config(&state.storage, &namespace, &cfg).await {
        return Json(ReturnData::err(&format!("保存失败: {e:#}"))).into_response();
    }
    Json(ReturnData::ok(config_payload(&cfg, &namespace))).into_response()
}

/// 立即执行一次自动同步
pub async fn rss_auto_import_run(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
    headers: HeaderMap,
    body: Option<axum::body::Bytes>,
) -> Response {
    let namespace = match resolve_namespace(&state, &params, &headers).await {
        Ok(ns) => ns,
        Err(ret) => return Json(ret).into_response(),
    };
    let body_json = body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok());
    if let Err(ret) = check_manager_auth(&state, &params, &headers, body_json.as_ref()).await {
        return Json(ret).into_response();
    }
    let force = body_json
        .as_ref()
        .and_then(|v| v.get("forceFullScan"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let started = crate::service::rss_import::spawn_background_import(
        state.storage.clone(),
        namespace.clone(),
        force,
    );
    if !started {
        return Json(ReturnData::ok(json!({
            "started": false,
            "running": true,
            "message": "已有同步任务在运行中",
        })))
        .into_response();
    }
    Json(ReturnData::ok(json!({
        "started": true,
        "running": true,
        "message": "已在后台开始同步订阅源",
    })))
    .into_response()
}
