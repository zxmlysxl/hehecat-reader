//! RSS 订阅源实体（阅读3.0 RSS 源格式）
//!
//! 字段名与阅读3.0 订阅源 JSON 一致（camelCase）：
//! sourceName / sourceUrl / sourceGroup / sourceIcon / ruleArticles / ruleTitle /
//! ruleLink / ruleDescription / ruleContent / rulePubDate / ruleImage /
//! ruleNextPage / enableJs / loadWithBaseUrl / header / sortUrl / singleUrl。
//!
//! 未知字段不丢：raw_json 保底（导入后原样回写）。

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// 源仓库 JSON 的数字字段常以字符串下发，容忍 数字/数字字符串/null
fn lenient_i64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    use serde::de::Error;
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .ok_or_else(|| D::Error::custom("invalid number")),
        serde_json::Value::String(t) => t
            .trim()
            .parse::<i64>()
            .or_else(|_| t.trim().parse::<f64>().map(|f| f as i64))
            .map_err(|_| D::Error::custom("invalid number string")),
        serde_json::Value::Null => Ok(0),
        _ => Err(D::Error::custom("invalid number")),
    }
}

/// 宽松可选字符串：字符串/数字/布尔/null 都接受（部分源仓库 singleUrl 用 true/false）
fn lenient_opt_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    use serde::de::Error;
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::String(s) => Ok(Some(s)),
        serde_json::Value::Bool(b) => Ok(Some(b.to_string())),
        serde_json::Value::Number(n) => Ok(Some(n.to_string())),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            Err(D::Error::custom("expected string"))
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow)]
#[serde(default)]
pub struct RssSource {
    #[serde(rename = "sourceUrl")]
    #[sqlx(rename = "source_url")]
    pub source_url: String,
    #[serde(rename = "sourceName")]
    #[sqlx(rename = "source_name")]
    pub source_name: String,
    #[serde(rename = "sourceGroup")]
    #[sqlx(rename = "source_group")]
    pub source_group: Option<String>,
    #[serde(rename = "sourceIcon")]
    #[sqlx(rename = "source_icon")]
    pub source_icon: Option<String>,
    #[serde(rename = "sourceComment")]
    #[sqlx(rename = "source_comment")]
    pub source_comment: Option<String>,
    pub enabled: bool,
    #[serde(rename = "customOrder")]
    #[sqlx(rename = "custom_order")]
    #[serde(deserialize_with = "lenient_i64")]
    pub custom_order: i64,
    #[serde(rename = "enableJs")]
    #[sqlx(rename = "enable_js")]
    pub enable_js: bool,
    #[serde(rename = "loadWithBaseUrl")]
    #[sqlx(rename = "load_with_base_url")]
    pub load_with_base_url: bool,
    #[serde(deserialize_with = "lenient_opt_string")]
    pub header: Option<String>,
    #[serde(rename = "ruleArticles")]
    #[sqlx(rename = "rule_articles")]
    pub rule_articles: Option<String>,
    #[serde(rename = "ruleNextPage")]
    #[sqlx(rename = "rule_next_page")]
    pub rule_next_page: Option<String>,
    #[serde(rename = "ruleTitle")]
    #[sqlx(rename = "rule_title")]
    pub rule_title: Option<String>,
    #[serde(rename = "ruleLink")]
    #[sqlx(rename = "rule_link")]
    pub rule_link: Option<String>,
    #[serde(rename = "ruleDescription")]
    #[sqlx(rename = "rule_description")]
    pub rule_description: Option<String>,
    #[serde(rename = "ruleContent")]
    #[sqlx(rename = "rule_content")]
    pub rule_content: Option<String>,
    #[serde(rename = "rulePubDate")]
    #[sqlx(rename = "rule_pub_date")]
    pub rule_pub_date: Option<String>,
    #[serde(rename = "ruleImage")]
    #[sqlx(rename = "rule_image")]
    pub rule_image: Option<String>,
    #[serde(rename = "sortUrl")]
    #[sqlx(rename = "sort_url")]
    #[serde(deserialize_with = "lenient_opt_string")]
    pub sort_url: Option<String>,
    #[serde(rename = "singleUrl")]
    #[sqlx(rename = "single_url")]
    #[serde(deserialize_with = "lenient_opt_string")]
    pub single_url: Option<String>,
    #[serde(rename = "articleStyle")]
    #[sqlx(rename = "article_style")]
    #[serde(deserialize_with = "lenient_i64")]
    pub article_style: i64,
    #[serde(rename = "lastUpdateTime")]
    #[sqlx(rename = "last_update_time")]
    #[serde(deserialize_with = "lenient_i64")]
    pub last_update_time: i64,
    #[serde(rename = "updatedAt")]
    #[sqlx(rename = "updated_at")]
    #[serde(deserialize_with = "lenient_i64")]
    pub updated_at: i64,
    /// 导入时的原始 JSON（未知字段保底，可原样回写）
    #[serde(skip)]
    #[sqlx(default)]
    pub raw_json: Option<String>,
}

/// 订阅文章（一条 feed item）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RssArticle {
    pub title: String,
    pub link: String,
    pub image: String,
    #[serde(rename = "pubDate")]
    pub pub_date: String,
    pub description: String,
    pub content: String,
    pub source_url: String,
    pub source_name: String,
}
