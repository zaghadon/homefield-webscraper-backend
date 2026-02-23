use anyhow::Result;
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

use crate::crawler::{self, CrawlerConfig};

/// Starts the background job worker. Polls the jobs table for pending work.
pub async fn start_worker(pool: PgPool) {
    tracing::info!("Job worker started");

    loop {
        match poll_and_execute(&pool).await {
            Ok(true) => {
                // Processed a job, immediately check for more
                continue;
            }
            Ok(false) => {
                // No jobs, wait before polling again
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Err(e) => {
                tracing::error!("Job worker error: {}", e);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

/// Attempts to claim and execute one pending job. Returns true if a job was processed.
async fn poll_and_execute(pool: &PgPool) -> Result<bool> {
    // Claim the highest-priority pending job atomically
    let job = sqlx::query_as::<_, JobRow>(
        r#"UPDATE jobs SET status = 'running', started_at = NOW()
           WHERE id = (
               SELECT id FROM jobs
               WHERE status = 'pending'
               ORDER BY priority DESC, created_at ASC
               LIMIT 1
               FOR UPDATE SKIP LOCKED
           )
           RETURNING id, job_type, campaign_id, payload, retry_count"#,
    )
    .fetch_optional(pool)
    .await?;

    let job = match job {
        Some(j) => j,
        None => return Ok(false),
    };

    tracing::info!("Processing job {} (type: {})", job.id, job.job_type);

    let result = match job.job_type.as_str() {
        "import_urls" => handle_import_urls(pool, &job).await,
        "crawl" => handle_crawl(pool, &job).await,
        "process_campaign" => handle_process_campaign(pool, &job).await,
        other => {
            tracing::warn!("Unknown job type: {}", other);
            Err(anyhow::anyhow!("Unknown job type: {}", other))
        }
    };

    match result {
        Ok(()) => {
            sqlx::query("UPDATE jobs SET status = 'completed', completed_at = NOW() WHERE id = $1")
                .bind(job.id)
                .execute(pool)
                .await?;
            tracing::info!("Job {} completed", job.id);
        }
        Err(e) => {
            let error_msg = e.to_string();
            if job.retry_count < 3 {
                sqlx::query(
                    "UPDATE jobs SET status = 'pending', error = $2, retry_count = retry_count + 1 WHERE id = $1",
                )
                .bind(job.id)
                .bind(&error_msg)
                .execute(pool)
                .await?;
                tracing::warn!("Job {} failed, will retry: {}", job.id, error_msg);
            } else {
                sqlx::query(
                    "UPDATE jobs SET status = 'failed', completed_at = NOW(), error = $2 WHERE id = $1",
                )
                .bind(job.id)
                .bind(&error_msg)
                .execute(pool)
                .await?;
                tracing::error!("Job {} failed permanently: {}", job.id, error_msg);
            }
        }
    }

    Ok(true)
}

/// import_urls: Insert URLs into url_metadata, then queue a crawl job
async fn handle_import_urls(pool: &PgPool, job: &JobRow) -> Result<()> {
    let urls: Vec<String> = job
        .payload
        .get("urls")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    if urls.is_empty() {
        return Ok(());
    }

    let mut imported = 0u64;
    for url in &urls {
        let domain: Option<String> = url::Url::parse(url)
            .ok()
            .and_then(|u: url::Url| u.host_str().map(|s: &str| s.to_string()));

        let r = sqlx::query(
            "INSERT INTO url_metadata (url, domain) VALUES ($1, $2) ON CONFLICT (url) DO NOTHING",
        )
        .bind(url)
        .bind(&domain)
        .execute(pool)
        .await?;

        imported += r.rows_affected();
    }

    tracing::info!("Imported {} of {} URLs", imported, urls.len());

    // Queue crawl job for these URLs
    let crawl_job_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO jobs (id, job_type, campaign_id, payload, status, priority) VALUES ($1, 'crawl', $2, $3, 'pending', 5)",
    )
    .bind(crawl_job_id)
    .bind(job.campaign_id)
    .bind(serde_json::json!({ "urls": urls }))
    .execute(pool)
    .await?;

    Ok(())
}

/// crawl: Fetch and parse HTML for a batch of URLs
async fn handle_crawl(pool: &PgPool, job: &JobRow) -> Result<()> {
    let urls: Vec<String> = job
        .payload
        .get("urls")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    if urls.is_empty() {
        return Ok(());
    }

    // Load config from DB
    let concurrency: i64 = load_config_int(pool, "crawl_concurrency").await.unwrap_or(50);
    let timeout: i64 = load_config_int(pool, "crawl_timeout_secs").await.unwrap_or(10);

    let config = CrawlerConfig {
        concurrency: concurrency as usize,
        timeout_secs: timeout as u64,
        max_retries: 3,
    };

    let crawled = crawler::crawl_urls(pool, &urls, &config).await?;
    tracing::info!("Crawled {}/{} URLs", crawled, urls.len());

    // Update campaign stats if linked
    if let Some(campaign_id) = job.campaign_id {
        sqlx::query(
            "UPDATE campaigns SET urls_processed = COALESCE(urls_processed, 0) + $2 WHERE id = $1",
        )
        .bind(campaign_id)
        .bind(crawled as i32)
        .execute(pool)
        .await?;
    }

    Ok(())
}

/// process_campaign: Full pipeline — crawl all campaign URLs, then score them
async fn handle_process_campaign(pool: &PgPool, job: &JobRow) -> Result<()> {
    let campaign_id = job
        .campaign_id
        .ok_or_else(|| anyhow::anyhow!("process_campaign requires campaign_id"))?;

    // Mark campaign as running
    sqlx::query("UPDATE campaigns SET status = 'running' WHERE id = $1")
        .bind(campaign_id)
        .execute(pool)
        .await?;

    // Get all URLs associated with this campaign (from relevancy_checks or url_metadata)
    // For now, crawl any uncrawled URLs in url_metadata
    let uncrawled: Vec<(String,)> = sqlx::query_as(
        "SELECT url FROM url_metadata WHERE status_code IS NULL LIMIT 10000",
    )
    .fetch_all(pool)
    .await?;

    if !uncrawled.is_empty() {
        let urls: Vec<String> = uncrawled.into_iter().map(|(u,)| u).collect();
        let crawl_job_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO jobs (id, job_type, campaign_id, payload, status, priority) VALUES ($1, 'crawl', $2, $3, 'pending', 8)",
        )
        .bind(crawl_job_id)
        .bind(campaign_id)
        .bind(serde_json::json!({ "urls": urls }))
        .execute(pool)
        .await?;
    }

    // Score via Claude API if ANTHROPIC_API_KEY is set
    let reference_url: Option<String> = sqlx::query_as::<_, (Option<String>,)>(
        "SELECT reference_url FROM campaigns WHERE id = $1"
    )
    .bind(campaign_id)
    .fetch_one(pool)
    .await?
    .0;

    if std::env::var("ANTHROPIC_API_KEY").is_ok() {
        if let Some(ref_url) = &reference_url {
            match crate::scorer::score_campaign(pool, campaign_id, ref_url).await {
                Ok(result) => {
                    tracing::info!(
                        "Campaign {} scored: {} scored, {} filtered, {} approved, {} rejected, cost ${:.4}",
                        campaign_id, result.urls_scored, result.urls_filtered,
                        result.urls_approved, result.urls_rejected, result.cost_usd
                    );
                }
                Err(e) => {
                    tracing::error!("Scoring failed for campaign {}: {}", campaign_id, e);
                }
            }
        } else {
            tracing::warn!("Campaign {} has no reference URL, skipping scoring", campaign_id);
        }
    } else {
        tracing::info!("ANTHROPIC_API_KEY not set, skipping scoring for campaign {}", campaign_id);
    }

    // Calculate duration and mark completed
    sqlx::query(
        r#"UPDATE campaigns SET
           status = 'completed',
           completed_at = NOW(),
           duration_seconds = EXTRACT(EPOCH FROM (NOW() - COALESCE(started_at, created_at)))::INT
           WHERE id = $1"#,
    )
    .bind(campaign_id)
    .execute(pool)
    .await?;

    Ok(())
}

async fn load_config_int(pool: &PgPool, key: &str) -> Option<i64> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT config_value FROM system_config WHERE config_key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .ok()?;
    row.and_then(|(v,)| v.as_i64())
}

#[derive(sqlx::FromRow)]
struct JobRow {
    id: Uuid,
    job_type: String,
    campaign_id: Option<i32>,
    payload: serde_json::Value,
    retry_count: i32,
}
