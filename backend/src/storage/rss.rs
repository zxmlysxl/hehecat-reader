//! RSS 订阅源存储（按命名空间隔离，source_url 为主键）

use anyhow::Result;

use crate::model::RssSource;
use crate::storage::Storage;

impl Storage {
    /// 列出命名空间下的全部订阅源
    pub async fn get_rss_sources(&self, ns: &str) -> Result<Vec<RssSource>> {
        let rows = sqlx::query_as::<_, RssSource>(
            "SELECT source_url, source_name, source_group, source_icon, source_comment,\
                    enabled, custom_order, enable_js, load_with_base_url, header,\
                    rule_articles, rule_next_page, rule_title, rule_link,\
                    rule_description, rule_content, rule_pub_date, rule_image,\
                    sort_url, single_url, article_style, last_update_time, updated_at \
             FROM rss_sources WHERE user_namespace = ?1 \
             ORDER BY custom_order ASC, source_name ASC",
        )
        .bind(ns)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// 取单个订阅源
    pub async fn get_rss_source(&self, ns: &str, source_url: &str) -> Result<Option<RssSource>> {
        let row = sqlx::query_as::<_, RssSource>(
            "SELECT source_url, source_name, source_group, source_icon, source_comment,\
                    enabled, custom_order, enable_js, load_with_base_url, header,\
                    rule_articles, rule_next_page, rule_title, rule_link,\
                    rule_description, rule_content, rule_pub_date, rule_image,\
                    sort_url, single_url, article_style, last_update_time, updated_at \
             FROM rss_sources WHERE user_namespace = ?1 AND source_url = ?2",
        )
        .bind(ns)
        .bind(source_url)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    /// 保存（upsert）单个订阅源
    pub async fn save_rss_source(&self, ns: &str, source: &RssSource) -> Result<()> {
        upsert_rss_source(&self.pool, ns, source).await
    }

    /// 批量保存订阅源（单事务），返回 (新增条数, 更新条数)
    pub async fn save_rss_sources_counted(
        &self,
        ns: &str,
        sources: &[RssSource],
    ) -> Result<(usize, usize)> {
        let mut tx = self.begin_immediate().await?;
        let mut inserted = 0usize;
        let mut updated = 0usize;
        for src in sources {
            if src.source_url.trim().is_empty() {
                continue;
            }
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM rss_sources WHERE user_namespace = ?1 AND source_url = ?2",
            )
            .bind(ns)
            .bind(&src.source_url)
            .fetch_optional(&mut *tx)
            .await?;
            upsert_rss_source_tx(&mut *tx, ns, src).await?;
            if exists.is_some() {
                updated += 1;
            } else {
                inserted += 1;
            }
        }
        tx.commit().await?;
        Ok((inserted, updated))
    }

    /// 删除订阅源
    pub async fn delete_rss_source(&self, ns: &str, source_url: &str) -> Result<u64> {
        let r = sqlx::query(
            "DELETE FROM rss_sources WHERE user_namespace = ?1 AND source_url = ?2",
        )
        .bind(ns)
        .bind(source_url)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected())
    }

    /// 已存在的订阅源 URL 集合（自动同步去重判断用）
    pub async fn rss_source_urls(&self, ns: &str) -> Result<Vec<String>> {
        let rows: Vec<String> =
            sqlx::query_scalar("SELECT source_url FROM rss_sources WHERE user_namespace = ?1")
                .bind(ns)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows)
    }
}

/// 单条 upsert（独立事务）
async fn upsert_rss_source(pool: &sqlx::SqlitePool, ns: &str, source: &RssSource) -> Result<()> {
    sqlx::query(
        "INSERT INTO rss_sources (user_namespace, source_url, source_name, source_group,\
                source_icon, source_comment, enabled, custom_order, enable_js,\
                load_with_base_url, header, rule_articles, rule_next_page, rule_title,\
                rule_link, rule_description, rule_content, rule_pub_date, rule_image,\
                sort_url, single_url, article_style, last_update_time, updated_at)\
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)\
         ON CONFLICT (user_namespace, source_url) DO UPDATE SET \
                source_name = excluded.source_name,\
                source_group = excluded.source_group,\
                source_icon = excluded.source_icon,\
                source_comment = excluded.source_comment,\
                enabled = excluded.enabled,\
                custom_order = excluded.custom_order,\
                enable_js = excluded.enable_js,\
                load_with_base_url = excluded.load_with_base_url,\
                header = excluded.header,\
                rule_articles = excluded.rule_articles,\
                rule_next_page = excluded.rule_next_page,\
                rule_title = excluded.rule_title,\
                rule_link = excluded.rule_link,\
                rule_description = excluded.rule_description,\
                rule_content = excluded.rule_content,\
                rule_pub_date = excluded.rule_pub_date,\
                rule_image = excluded.rule_image,\
                sort_url = excluded.sort_url,\
                single_url = excluded.single_url,\
                article_style = excluded.article_style,\
                last_update_time = excluded.last_update_time,\
                updated_at = excluded.updated_at",
    )
    .bind(ns)
    .bind(&source.source_url)
    .bind(&source.source_name)
    .bind(&source.source_group)
    .bind(&source.source_icon)
    .bind(&source.source_comment)
    .bind(source.enabled)
    .bind(source.custom_order)
    .bind(source.enable_js)
    .bind(source.load_with_base_url)
    .bind(&source.header)
    .bind(&source.rule_articles)
    .bind(&source.rule_next_page)
    .bind(&source.rule_title)
    .bind(&source.rule_link)
    .bind(&source.rule_description)
    .bind(&source.rule_content)
    .bind(&source.rule_pub_date)
    .bind(&source.rule_image)
    .bind(&source.sort_url)
    .bind(&source.single_url)
    .bind(source.article_style)
    .bind(source.last_update_time)
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(pool)
    .await?;
    Ok(())
}

/// 单条 upsert（复用外层事务）
async fn upsert_rss_source_tx(
    tx: &mut sqlx::SqliteConnection,
    ns: &str,
    source: &RssSource,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO rss_sources (user_namespace, source_url, source_name, source_group,\
                source_icon, source_comment, enabled, custom_order, enable_js,\
                load_with_base_url, header, rule_articles, rule_next_page, rule_title,\
                rule_link, rule_description, rule_content, rule_pub_date, rule_image,\
                sort_url, single_url, article_style, last_update_time, updated_at)\
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)\
         ON CONFLICT (user_namespace, source_url) DO UPDATE SET \
                source_name = excluded.source_name,\
                source_group = excluded.source_group,\
                source_icon = excluded.source_icon,\
                source_comment = excluded.source_comment,\
                enabled = excluded.enabled,\
                custom_order = excluded.custom_order,\
                enable_js = excluded.enable_js,\
                load_with_base_url = excluded.load_with_base_url,\
                header = excluded.header,\
                rule_articles = excluded.rule_articles,\
                rule_next_page = excluded.rule_next_page,\
                rule_title = excluded.rule_title,\
                rule_link = excluded.rule_link,\
                rule_description = excluded.rule_description,\
                rule_content = excluded.rule_content,\
                rule_pub_date = excluded.rule_pub_date,\
                rule_image = excluded.rule_image,\
                sort_url = excluded.sort_url,\
                single_url = excluded.single_url,\
                article_style = excluded.article_style,\
                last_update_time = excluded.last_update_time,\
                updated_at = excluded.updated_at",
    )
    .bind(ns)
    .bind(&source.source_url)
    .bind(&source.source_name)
    .bind(&source.source_group)
    .bind(&source.source_icon)
    .bind(&source.source_comment)
    .bind(source.enabled)
    .bind(source.custom_order)
    .bind(source.enable_js)
    .bind(source.load_with_base_url)
    .bind(&source.header)
    .bind(&source.rule_articles)
    .bind(&source.rule_next_page)
    .bind(&source.rule_title)
    .bind(&source.rule_link)
    .bind(&source.rule_description)
    .bind(&source.rule_content)
    .bind(&source.rule_pub_date)
    .bind(&source.rule_image)
    .bind(&source.sort_url)
    .bind(&source.single_url)
    .bind(source.article_style)
    .bind(source.last_update_time)
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(&mut *tx)
    .await?;
    Ok(())
}
