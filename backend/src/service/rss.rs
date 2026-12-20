//! RSS 订阅源抓取与解析
//!
//! 支持三类源（阅读3.0 订阅源规则）：
//! 1. 标准 RSS/Atom 源：只填 sourceName + sourceUrl → 直接按 XML 解析 item/entry；
//! 2. 列表规则 + 描述规则源：ruleArticles 抓列表，ruleDescription 取摘要；
//! 3. 列表规则无描述规则源：只有列表规则，正文靠点开文章再取。

use anyhow::Result;
use std::collections::HashMap;

use crate::model::{RssArticle, RssSource};

/// 解析 header 字段（阅读3.0 允许 JSON 对象或 JS 对象字面量）
pub fn parse_header(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return out;
    }
    // 1) 标准 JSON
    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(obj) = v.as_object() {
                for (k, val) in obj {
                    let s = match val {
                        serde_json::Value::String(s) => s.clone(),
                        serde_json::Value::Number(n) => n.to_string(),
                        serde_json::Value::Bool(b) => b.to_string(),
                        _ => continue,
                    };
                    out.insert(k.clone(), s);
                }
                return out;
            }
        }
    }
    // 2) JS 对象字面量：{'UA': 'xxx', 'Cookie': 'yyy'}
    let inner = trimmed
        .trim_start_matches('{')
        .trim_end_matches('}')
        .to_string();
    for part in split_top_level(&inner) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((k, v)) = part.split_once(':') else {
            continue;
        };
        let key = clean_quotes(k.trim());
        let val = clean_quotes(v.trim());
        if key.is_empty() {
            continue;
        }
        out.insert(key, val);
    }
    out
}

/// 按顶层逗号切分（忽略引号/括号内的逗号）
fn split_top_level(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for ch in s.chars() {
        match quote {
            Some(q) => {
                cur.push(ch);
                if ch == q {
                    quote = None;
                }
            }
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    cur.push(ch);
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    cur.push(ch);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    cur.push(ch);
                }
                ',' if depth == 0 => {
                    out.push(cur.clone());
                    cur.clear();
                }
                _ => cur.push(ch),
            },
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

/// 去引号（单/双引号）
fn clean_quotes(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix('\'').unwrap_or(t);
    let t = t.strip_suffix('\'').unwrap_or(t);
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    t.trim().to_string()
}

/// 相对链接补全
fn abs_url(base: &str, link: &str) -> String {
    let link = link.trim();
    if link.is_empty() {
        return String::new();
    }
    if link.starts_with("http://") || link.starts_with("https://") || link.starts_with("//") {
        if let Some(rest) = link.strip_prefix("//") {
            let scheme = if base.starts_with("https") { "https" } else { "http" };
            return format!("{scheme}://{rest}");
        }
        return link.to_string();
    }
    if base.is_empty() {
        return link.to_string();
    }
    if let Some(rest) = link.strip_prefix('/') {
        if let Some(idx) = base.find("//") {
            let after = &base[idx + 2..];
            let host_end = after.find('/').unwrap_or(after.len());
            let origin = &base[..idx + 2 + host_end];
            return format!("{origin}/{rest}");
        }
    }
    match base.rfind('/') {
        Some(idx) => format!("{}{}", &base[..idx + 1], link),
        None => link.to_string(),
    }
}

/// 抓取订阅源文章列表
pub async fn fetch_articles(ns: &str, src: &RssSource) -> Result<Vec<RssArticle>> {
    let headers = parse_header(src.header.as_deref().unwrap_or(""));
    let resp = crate::service::crawler::fetch(
        &src.source_url,
        &headers,
        30,
        "GET",
        None,
        None,
        None,
    )
    .await
    .map_err(|e| anyhow::anyhow!("抓取订阅源失败: {e:#}"))?;
    let body = resp.body;
    let base_url = src.source_url.clone();

    let rule_articles = src
        .rule_articles
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(list_rule) = rule_articles else {
        // 标准 RSS / Atom
        return Ok(parse_standard_feed(&body, &base_url, src));
    };

    let items = extract_list_items(list_rule, &body, &base_url, src.enable_js);
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let title = extract_field(&item, src.rule_title.as_deref(), "");
        let link = extract_field(&item, src.rule_link.as_deref(), "");
        let pub_date = extract_field(&item, src.rule_pub_date.as_deref(), "");
        let image = extract_field(&item, src.rule_image.as_deref(), "");
        let description = extract_field(&item, src.rule_description.as_deref(), "");
        out.push(RssArticle {
            title,
            link: abs_url(&base_url, &link),
            image: abs_url(&base_url, &image),
            pub_date,
            description,
            content: String::new(),
            source_url: src.source_url.clone(),
            source_name: src.source_name.clone(),
        });
    }
    Ok(out)
}

/// 抽取文章正文（点开文章）
pub async fn fetch_article_content(
    ns: &str,
    src: &RssSource,
    article: &RssArticle,
) -> Result<String> {
    let desc_rule = src
        .rule_description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let content_rule = src
        .rule_content
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // 无描述/内容规则 → 直接用 feed 自带内容
    if desc_rule.is_none() && content_rule.is_none() {
        if !article.content.trim().is_empty() {
            return Ok(article.content.clone());
        }
        return Ok(article.description.clone());
    }

    let link = if article.link.trim().is_empty() {
        src.source_url.clone()
    } else {
        article.link.clone()
    };
    let headers = parse_header(src.header.as_deref().unwrap_or(""));
    let resp = crate::service::crawler::fetch(&link, &headers, 30, "GET", None, None, None)
        .await
        .map_err(|e| anyhow::anyhow!("抓取文章失败: {e:#}"))?;
    let body = resp.body;

    // 阅读3.0：有描述规则用描述规则，无则用内容规则
    let rule = desc_rule.or(content_rule).unwrap_or("");
    if rule.is_empty() {
        return Ok(body);
    }
    let html = extract_field(&body, Some(rule), "");
    if html.trim().is_empty() {
        // 规则没命中 → 退回 feed 内容
        if !article.content.trim().is_empty() {
            return Ok(article.content.clone());
        }
        return Ok(article.description.clone());
    }
    Ok(html)
}

/// 按列表规则抽取条目上下文（JSON 文本 / HTML 片段）
fn extract_list_items(rule: &str, body: &str, base_url: &str, enable_js: bool) -> Vec<String> {
    let parsed = crate::parser::parse_rule(rule);
    let mut items: Vec<String> = match parsed.kind {
        crate::parser::RuleKind::Css => crate::parser::css_chain::css_chain(rule, body),
        crate::parser::RuleKind::JsonPath
        | crate::parser::RuleKind::Regex
        | crate::parser::RuleKind::XPath => crate::parser::rule::apply(rule, body),
        crate::parser::RuleKind::Js => js_list_items(rule, body, base_url),
        _ => vec![],
    };
    if items.is_empty()
        && (rule.contains("<js>") || rule.trim_start().starts_with("@js:"))
        && enable_js
    {
        items = js_list_items(rule, body, base_url);
    }
    items
}

/// JS 列表规则（<js>...</js> 或 @js:）——eval 返回 JSON 数组
fn js_list_items(rule: &str, body: &str, base_url: &str) -> Vec<String> {
    let code = if rule.trim_start().starts_with("@js:") {
        rule.trim_start()[4..].to_string()
    } else if let Some(start) = rule.find("<js>") {
        let rest = &rule[start + 4..];
        let end = rest.find("</js>").unwrap_or(rest.len());
        rest[..end].to_string()
    } else {
        return vec![];
    };
    let mut vars = HashMap::new();
    vars.insert("result".to_string(), body.to_string());
    vars.insert("baseUrl".to_string(), base_url.to_string());
    vars.insert("key".to_string(), String::new());
    vars.insert("page".to_string(), "1".to_string());
    let Ok(result) = crate::parser::js::eval_js_json(&code, &vars) else {
        return vec![];
    };
    match result {
        serde_json::Value::Array(list) => list
            .iter()
            .map(|item| match item {
                serde_json::Value::Object(_) => item.to_string(),
                serde_json::Value::String(s) => s.clone(),
                _ => String::new(),
            })
            .filter(|s| !s.is_empty())
            .collect(),
        serde_json::Value::Object(_) => vec![result.to_string()],
        _ => vec![],
    }
}

/// 单字段提取（CSS / JSONPath / XPath / 正则 通用）
fn extract_field(context: &str, rule: Option<&str>, default: &str) -> String {
    let Some(rule) = rule.map(str::trim).filter(|s| !s.is_empty()) else {
        return default.to_string();
    };
    let parsed = crate::parser::parse_rule(rule);
    let values: Vec<String> = match parsed.kind {
        crate::parser::RuleKind::Css => crate::parser::css_chain::css_chain(rule, context),
        crate::parser::RuleKind::JsonPath
        | crate::parser::RuleKind::Regex
        | crate::parser::RuleKind::XPath => crate::parser::rule::apply(rule, context),
        crate::parser::RuleKind::Js => vec![],
        _ => vec![],
    };
    values
        .into_iter()
        .map(|v| v.trim().to_string())
        .find(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

// ---------------- 标准 RSS / Atom 解析（quick-xml） ----------------

#[derive(Debug, Default, Clone)]
struct XmlNode {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn child(&self, name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.name == name)
    }
    fn child_text(&self, name: &str) -> String {
        self.child(name).map(|c| c.text.trim().to_string()).unwrap_or_default()
    }
    fn attr(&self, key: &str) -> Option<String> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
    }
}


/// 解析 XML 元素属性
fn parse_attrs(e: &quick_xml::events::BytesStart<'_>) -> Vec<(String, String)> {
    e.attributes()
        .filter_map(|a| a.ok())
        .filter_map(|a| {
            let key = String::from_utf8_lossy(a.key.as_ref()).to_string();
            let val = a.unescape_value().ok()?.to_string();
            Some((key, val))
        })
        .collect()
}

/// 解析 XML（容错：忽略非法字符）
fn parse_xml(xml: &str) -> Option<XmlNode> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_end_names = false;

    let mut stack: Vec<XmlNode> = vec![XmlNode {
        name: "#root".to_string(),
        ..Default::default()
    }];
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let node = XmlNode {
                    name: String::from_utf8_lossy(e.name().as_ref()).to_string(),
                    attrs: parse_attrs(&e),
                    ..Default::default()
                };
                stack.push(node);
            }
            Ok(Event::Empty(e)) => {
                let node = XmlNode {
                    name: String::from_utf8_lossy(e.name().as_ref()).to_string(),
                    attrs: parse_attrs(&e),
                    ..Default::default()
                };
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(node);
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(node) = stack.last_mut() {
                    let raw = t.decode().unwrap_or_default().to_string();
                    let text = quick_xml::escape::unescape(&raw)
                        .map(|c| c.to_string())
                        .unwrap_or(raw);
                    node.text.push_str(&text);
                }
            }
            Ok(Event::CData(t)) => {
                if let Some(node) = stack.last_mut() {
                    let text = String::from_utf8_lossy(t.as_ref()).to_string();
                    node.text.push_str(&text);
                }
            }
            Ok(Event::End(_)) => {
                if stack.len() > 1 {
                    let node = stack.pop().unwrap();
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    stack.pop()
}

/// 标准 RSS / Atom → 文章列表
fn parse_standard_feed(body: &str, base_url: &str, src: &RssSource) -> Vec<RssArticle> {
    // RSS 2.0 / Atom 均为 XML；先按 XML 解析
    if let Some(root) = parse_xml(body) {
        let mut out = Vec::new();
        // 递归找 item / entry
        fn walk(node: &XmlNode, out: &mut Vec<XmlNode>) {
            for child in &node.children {
                if child.name == "item" || child.name == "entry" {
                    out.push(child.clone());
                } else {
                    walk(child, out);
                }
            }
        }
        let mut items = Vec::new();
        walk(&root, &mut items);
        for item in items {
            let title = item.child_text("title");
            // RSS: <link>文本</link>；Atom: <link href="..."/>
            let mut link = item.child_text("link");
            if link.is_empty() {
                if let Some(l) = item.child("link") {
                    link = l.attr("href").unwrap_or_default();
                }
            }
            let mut pub_date = item.child_text("pubDate");
            if pub_date.is_empty() {
                pub_date = item.child_text("updated");
            }
            if pub_date.is_empty() {
                pub_date = item.child_text("published");
            }
            let mut description = item.child_text("description");
            if description.is_empty() {
                description = item.child_text("summary");
            }
            let mut content = item.child_text("encoded");
            if content.is_empty() {
                content = item.child_text("content");
            }
            // 图片：enclosure/media:content/thumbnail
            let mut image = String::new();
            if let Some(enc) = item.child("enclosure") {
                image = enc.attr("url").unwrap_or_default();
            }
            if image.is_empty() {
                if let Some(mc) = item.child("content") {
                    image = mc.attr("url").unwrap_or_default();
                }
            }
            if image.is_empty() {
                if let Some(th) = item.child("thumbnail") {
                    image = th.attr("url").unwrap_or_default();
                }
            }
            if image.is_empty() {
                image = item.child_text("image");
            }
            out.push(RssArticle {
                title,
                link: abs_url(base_url, &link),
                image: abs_url(base_url, &image),
                pub_date,
                description,
                content,
                source_url: src.source_url.clone(),
                source_name: src.source_name.clone(),
            });
        }
        if !out.is_empty() {
            return out;
        }
    }
    // 退化：JSON 源（部分订阅源返回 JSON 数组）
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        let list = match &v {
            serde_json::Value::Array(a) => a.clone(),
            serde_json::Value::Object(o) => o
                .get("data")
                .or_else(|| o.get("list"))
                .or_else(|| o.get("items"))
                .and_then(|x| x.as_array())
                .cloned()
                .unwrap_or_default(),
            _ => vec![],
        };
        return list
            .iter()
            .filter_map(|item| {
                let obj = item.as_object()?;
                let pick = |keys: &[&str]| -> String {
                    for k in keys {
                        if let Some(val) = obj.get(*k) {
                            match val {
                                serde_json::Value::String(s) => return s.clone(),
                                serde_json::Value::Number(n) => return n.to_string(),
                                _ => {}
                            }
                        }
                    }
                    String::new()
                };
                let link = pick(&["url", "link", "href"]);
                let title = pick(&["title", "name", "text"]);
                if title.is_empty() && link.is_empty() {
                    return None;
                }
                Some(RssArticle {
                    title,
                    link: abs_url(base_url, &link),
                    image: abs_url(base_url, &pick(&["pic", "image", "img", "cover"])),
                    pub_date: pick(&["time", "pubDate", "date", "updated"]),
                    description: pick(&["intro", "description", "summary", "content"]),
                    content: String::new(),
                    source_url: src.source_url.clone(),
                    source_name: src.source_name.clone(),
                })
            })
            .collect();
    }
    Vec::new()
}
