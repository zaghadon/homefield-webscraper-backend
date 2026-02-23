use anyhow::Result;
use reqwest::Client;
use scraper::{Html, Selector};
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::Semaphore;
use std::sync::Arc;

#[allow(dead_code)]
pub struct CrawlerConfig {
    pub concurrency: usize,
    pub timeout_secs: u64,
    pub max_retries: u32,
}

impl Default for CrawlerConfig {
    fn default() -> Self {
        Self {
            concurrency: 50,
            timeout_secs: 10,
            max_retries: 3,
        }
    }
}

#[derive(Debug, Default)]
#[allow(dead_code)]
pub struct CrawlResult {
    pub url: String,
    pub title: Option<String>,
    pub meta_description: Option<String>,
    pub h1: Option<String>,
    pub h2s: Vec<String>,
    pub body_snippet: Option<String>,
    pub schema_types: Vec<String>,
    pub status_code: Option<i32>,
    pub canonical_url: Option<String>,
}

fn extract_text(doc: &Html, selector_str: &str) -> Option<String> {
    let sel = Selector::parse(selector_str).ok()?;
    doc.select(&sel).next().map(|el| {
        el.text().collect::<Vec<_>>().join(" ").trim().to_string()
    }).filter(|s| !s.is_empty())
}

fn extract_all_text(doc: &Html, selector_str: &str) -> Vec<String> {
    let sel = match Selector::parse(selector_str) {
        Ok(s) => s,
        Err(_) => return vec![],
    };
    doc.select(&sel)
        .map(|el| el.text().collect::<Vec<_>>().join(" ").trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn extract_attr(doc: &Html, selector_str: &str, attr: &str) -> Option<String> {
    let sel = Selector::parse(selector_str).ok()?;
    doc.select(&sel)
        .next()
        .and_then(|el| el.value().attr(attr).map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
}

fn extract_schema_types(doc: &Html) -> Vec<String> {
    let mut types = Vec::new();

    // JSON-LD
    if let Ok(sel) = Selector::parse("script[type='application/ld+json']") {
        for el in doc.select(&sel) {
            let text = el.text().collect::<String>();
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                extract_types_from_json(&val, &mut types);
            }
        }
    }

    // Microdata
    if let Ok(sel) = Selector::parse("[itemtype]") {
        for el in doc.select(&sel) {
            if let Some(itemtype) = el.value().attr("itemtype") {
                if let Some(t) = itemtype.rsplit('/').next() {
                    types.push(t.to_string());
                }
            }
        }
    }

    types.sort();
    types.dedup();
    types
}

fn extract_types_from_json(val: &serde_json::Value, types: &mut Vec<String>) {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(t) = map.get("@type") {
                match t {
                    serde_json::Value::String(s) => types.push(s.clone()),
                    serde_json::Value::Array(arr) => {
                        for v in arr {
                            if let serde_json::Value::String(s) = v {
                                types.push(s.clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
            for v in map.values() {
                extract_types_from_json(v, types);
            }
        }
        serde_json::Value::Array(arr) => {
            for v in arr {
                extract_types_from_json(v, types);
            }
        }
        _ => {}
    }
}

fn extract_body_snippet(doc: &Html) -> Option<String> {
    let sel = Selector::parse("body").ok()?;
    let body = doc.select(&sel).next()?;
    let text: String = body
        .text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        None
    } else {
        Some(text.chars().take(1500).collect())
    }
}

async fn crawl_single(client: &Client, url: &str, timeout_secs: u64) -> CrawlResult {
    let mut result = CrawlResult {
        url: url.to_string(),
        ..Default::default()
    };

    let response = match client
        .get(url)
        .timeout(Duration::from_secs(timeout_secs))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("Failed to fetch {}: {}", url, e);
            return result;
        }
    };

    result.status_code = Some(response.status().as_u16() as i32);

    let body = match response.text().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("Failed to read body for {}: {}", url, e);
            return result;
        }
    };

    let doc = Html::parse_document(&body);

    result.title = extract_text(&doc, "title");
    result.meta_description = extract_attr(&doc, "meta[name='description']", "content");
    result.h1 = extract_text(&doc, "h1");
    result.h2s = extract_all_text(&doc, "h2");
    result.body_snippet = extract_body_snippet(&doc);
    result.schema_types = extract_schema_types(&doc);
    result.canonical_url = extract_attr(&doc, "link[rel='canonical']", "href");

    result
}

pub async fn crawl_urls(pool: &PgPool, urls: &[String], config: &CrawlerConfig) -> Result<usize> {
    let client = Client::builder()
        .timeout(Duration::from_secs(config.timeout_secs))
        .redirect(reqwest::redirect::Policy::limited(5))
        .user_agent("RelevanceEngine/0.1")
        .build()?;

    let semaphore = Arc::new(Semaphore::new(config.concurrency));
    let client = Arc::new(client);
    let pool = pool.clone();

    let mut handles = Vec::new();

    for url in urls {
        let permit = semaphore.clone().acquire_owned().await?;
        let client = client.clone();
        let pool = pool.clone();
        let url = url.clone();
        let timeout = config.timeout_secs;

        let handle = tokio::spawn(async move {
            let result = crawl_single(&client, &url, timeout).await;

            let domain = url::Url::parse(&url)
                .ok()
                .and_then(|u: url::Url| u.host_str().map(|s: &str| s.to_string()));

            let h2s: Vec<String> = result.h2s;
            let schema_types: Vec<String> = result.schema_types;

            let _ = sqlx::query(
                r#"INSERT INTO url_metadata (url, domain, title, meta_description, h1, h2s, body_snippet, schema_types, status_code, canonical_url)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                   ON CONFLICT (url) DO UPDATE SET
                     domain = COALESCE($2, url_metadata.domain),
                     title = COALESCE($3, url_metadata.title),
                     meta_description = COALESCE($4, url_metadata.meta_description),
                     h1 = COALESCE($5, url_metadata.h1),
                     h2s = COALESCE($6, url_metadata.h2s),
                     body_snippet = COALESCE($7, url_metadata.body_snippet),
                     schema_types = COALESCE($8, url_metadata.schema_types),
                     status_code = COALESCE($9, url_metadata.status_code),
                     canonical_url = COALESCE($10, url_metadata.canonical_url),
                     last_crawled_at = NOW(),
                     crawl_count = url_metadata.crawl_count + 1"#,
            )
            .bind(&url)
            .bind(&domain)
            .bind(&result.title)
            .bind(&result.meta_description)
            .bind(&result.h1)
            .bind(&h2s)
            .bind(&result.body_snippet)
            .bind(&schema_types)
            .bind(result.status_code)
            .bind(&result.canonical_url)
            .execute(&pool)
            .await
            .map_err(|e| tracing::error!("Failed to upsert URL {}: {}", url, e));

            drop(permit);
        });

        handles.push(handle);
    }

    let mut success_count = 0;
    for handle in handles {
        if handle.await.is_ok() {
            success_count += 1;
        }
    }

    Ok(success_count)
}

/// Refresh stale URLs: HEAD check, re-crawl if still live
pub async fn refresh_stale_urls(pool: &PgPool) -> Result<usize> {
    // Load stale threshold from config
    let threshold_days: i64 = sqlx::query_as::<_, (serde_json::Value,)>(
        "SELECT config_value FROM system_config WHERE config_key = 'stale_threshold_days'"
    )
    .fetch_optional(pool)
    .await?
    .and_then(|(v,)| v.as_i64())
    .unwrap_or(30);

    let stale_urls: Vec<(i32, String)> = sqlx::query_as(
        &format!(
            "SELECT id, url FROM url_metadata WHERE last_crawled_at < NOW() - INTERVAL '{} days' LIMIT 1000",
            threshold_days
        )
    )
    .fetch_all(pool)
    .await?;

    if stale_urls.is_empty() {
        return Ok(0);
    }

    tracing::info!("Found {} stale URLs to refresh", stale_urls.len());

    let client = Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("RelevanceEngine/0.1")
        .build()?;

    let mut to_recrawl = Vec::new();

    for (id, url) in &stale_urls {
        match client.head(url).send().await {
            Ok(resp) => {
                let status = resp.status().as_u16() as i32;
                if status == 200 {
                    to_recrawl.push(url.clone());
                } else {
                    // Mark with current status code
                    let _ = sqlx::query(
                        "UPDATE url_metadata SET status_code = $1, last_crawled_at = NOW() WHERE id = $2"
                    )
                    .bind(status)
                    .bind(id)
                    .execute(pool)
                    .await;
                }
            }
            Err(_) => {
                let _ = sqlx::query(
                    "UPDATE url_metadata SET status_code = 0, last_crawled_at = NOW() WHERE id = $1"
                )
                .bind(id)
                .execute(pool)
                .await;
            }
        }
    }

    if !to_recrawl.is_empty() {
        let config = CrawlerConfig::default();
        crawl_urls(pool, &to_recrawl, &config).await?;
    }

    Ok(to_recrawl.len())
}
