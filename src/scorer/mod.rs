use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

#[derive(Debug, Serialize)]
pub struct ScoringResult {
    pub urls_scored: usize,
    pub urls_filtered: usize,
    pub urls_approved: usize,
    pub urls_rejected: usize,
    pub api_calls: usize,
    pub tokens_used: i64,
    pub cost_usd: f64,
}

#[derive(Debug, Deserialize)]
struct ClaudeResponse {
    content: Vec<ContentBlock>,
    usage: Option<ClaudeUsage>,
}

#[derive(Debug, Deserialize)]
struct ContentBlock {
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClaudeUsage {
    input_tokens: i64,
    output_tokens: i64,
}

#[derive(Debug, Deserialize)]
pub struct UrlScore {
    pub url: String,
    pub total_score: i32,
    pub relevancy_score: Option<i32>,
    pub quality_score: Option<i32>,
    pub authority_score: Option<i32>,
    pub reasoning: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
pub(crate) struct UrlData {
    url: String,
    title: Option<String>,
    meta_description: Option<String>,
    h1: Option<String>,
    h2s: Option<Vec<String>>,
    body_snippet: Option<String>,
    schema_types: Option<Vec<String>>,
}

async fn load_config_str(pool: &PgPool, key: &str) -> Option<String> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT config_value FROM system_config WHERE config_key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .ok()?;
    row.map(|(v,)| match v {
        serde_json::Value::String(s) => s,
        other => other.to_string(),
    })
}

async fn load_config_json(pool: &PgPool, key: &str) -> Option<serde_json::Value> {
    let row: Option<(serde_json::Value,)> =
        sqlx::query_as("SELECT config_value FROM system_config WHERE config_key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .ok()?;
    row.map(|(v,)| v)
}

async fn load_config_int(pool: &PgPool, key: &str) -> Option<i64> {
    load_config_json(pool, key).await.and_then(|v| v.as_i64())
}

/// Score all URLs in a campaign using Claude API.
/// Pre-filters by schema type, batches the rest, scores, and records results.
pub async fn score_campaign(
    pool: &PgPool,
    campaign_id: i32,
    reference_url: &str,
) -> Result<ScoringResult> {
    let api_key = std::env::var("ANTHROPIC_API_KEY")
        .map_err(|_| anyhow::anyhow!("ANTHROPIC_API_KEY not set"))?;

    // Load config
    let model = load_config_str(pool, "ai_model")
        .await
        .unwrap_or_else(|| "claude-sonnet-4-20250514".to_string())
        .replace('"', "");
    let batch_size = load_config_int(pool, "ai_batch_size").await.unwrap_or(20) as usize;
    let prompt_template = load_config_str(pool, "ai_prompt").await.unwrap_or_default();

    let weights = load_config_json(pool, "scoring_weights").await.unwrap_or(serde_json::json!({
        "relevancy": 40, "quality": 30, "authority": 30
    }));
    let thresholds = load_config_json(pool, "decision_thresholds").await.unwrap_or(serde_json::json!({
        "approve": 75, "reject": 65
    }));
    let reject_schemas: Vec<String> = load_config_json(pool, "schema_auto_reject")
        .await
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_else(|| vec![
            "Product".into(), "LocalBusiness".into(),
            "Organization".into(), "JobPosting".into(),
        ]);

    let approve_threshold = thresholds.get("approve").and_then(|v| v.as_i64()).unwrap_or(75) as i32;
    let reject_threshold = thresholds.get("reject").and_then(|v| v.as_i64()).unwrap_or(65) as i32;

    // Fetch all URLs for this campaign that have been crawled
    let all_urls: Vec<UrlData> = sqlx::query_as(
        r#"SELECT um.url, um.title, um.meta_description, um.h1, um.h2s, um.body_snippet, um.schema_types
           FROM url_metadata um
           WHERE um.status_code = 200
           AND um.url IN (
               SELECT target_url FROM relevancy_checks WHERE campaign_id = $1
               UNION
               SELECT url FROM url_metadata
           )
           ORDER BY um.id
           LIMIT 50000"#,
    )
    .bind(campaign_id)
    .fetch_all(pool)
    .await?;

    // Schema pre-filtering
    let mut filtered_count = 0usize;
    let mut scoreable_urls: Vec<&UrlData> = Vec::new();

    for url_data in &all_urls {
        let dominated_by_reject = url_data
            .schema_types
            .as_ref()
            .map(|types| types.iter().any(|t| reject_schemas.contains(t)))
            .unwrap_or(false);

        if dominated_by_reject {
            filtered_count += 1;
            // Insert as auto-rejected
            let _ = sqlx::query(
                "INSERT INTO relevancy_checks (campaign_id, target_url, total_score, reasoning, checked_at)
                 VALUES ($1, $2, 0, 'Auto-rejected: schema type in reject list', NOW())
                 ON CONFLICT DO NOTHING"
            )
            .bind(campaign_id)
            .bind(&url_data.url)
            .execute(pool)
            .await;
        } else {
            scoreable_urls.push(url_data);
        }
    }

    tracing::info!(
        "Campaign {}: {} URLs total, {} filtered by schema, {} to score",
        campaign_id, all_urls.len(), filtered_count, scoreable_urls.len()
    );

    // Crawl reference URL content for context
    let ref_content = fetch_reference_content(reference_url).await.unwrap_or_default();

    // Batch and score
    let client = reqwest::Client::new();
    let mut total_tokens: i64 = 0;
    let mut total_api_calls: usize = 0;
    let mut total_approved: usize = 0;
    let mut total_rejected: usize = 0;
    let mut total_scored: usize = 0;

    for batch in scoreable_urls.chunks(batch_size) {
        let prompt = build_prompt(&prompt_template, &ref_content, batch, &weights);

        let body = serde_json::json!({
            "model": model,
            "max_tokens": 4096,
            "messages": [{
                "role": "user",
                "content": prompt
            }]
        });

        let response = client
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await;

        total_api_calls += 1;

        let response = match response {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("Claude API request failed: {}", e);
                continue;
            }
        };

        let status = response.status();
        let response_text = response.text().await.unwrap_or_default();

        if !status.is_success() {
            tracing::error!("Claude API returned {}: {}", status, response_text);
            continue;
        }

        let claude_resp: ClaudeResponse = match serde_json::from_str(&response_text) {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("Failed to parse Claude response: {}", e);
                continue;
            }
        };

        // Track tokens
        if let Some(usage) = &claude_resp.usage {
            total_tokens += usage.input_tokens + usage.output_tokens;
        }

        // Extract scores from response text
        let text = claude_resp
            .content
            .iter()
            .filter_map(|c| c.text.as_deref())
            .collect::<Vec<_>>()
            .join("");

        let scores = parse_scores(&text);

        for score in &scores {
            let approved = score.total_score >= approve_threshold;
            let rejected = score.total_score < reject_threshold;

            if approved {
                total_approved += 1;
            }
            if rejected {
                total_rejected += 1;
            }

            let _ = sqlx::query(
                r#"INSERT INTO relevancy_checks
                   (campaign_id, target_url, total_score, relevancy_score, quality_score, authority_score, reasoning, checked_at)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())
                   ON CONFLICT DO NOTHING"#,
            )
            .bind(campaign_id)
            .bind(&score.url)
            .bind(score.total_score)
            .bind(score.relevancy_score)
            .bind(score.quality_score)
            .bind(score.authority_score)
            .bind(&score.reasoning)
            .execute(pool)
            .await;

            total_scored += 1;
        }
    }

    // Estimate cost (Claude Sonnet: ~$3/MTok input, ~$15/MTok output; rough average)
    let cost_usd = (total_tokens as f64) * 0.005 / 1000.0;

    // Update campaign
    sqlx::query(
        r#"UPDATE campaigns SET
           urls_approved = $2, urls_rejected = $3,
           claude_api_calls = $4, tokens_used = $5, estimated_cost_usd = $6
           WHERE id = $1"#,
    )
    .bind(campaign_id)
    .bind(total_approved as i32)
    .bind(total_rejected as i32)
    .bind(total_api_calls as i32)
    .bind(total_tokens as i32)
    .bind(cost_usd)
    .execute(pool)
    .await?;

    Ok(ScoringResult {
        urls_scored: total_scored,
        urls_filtered: filtered_count,
        urls_approved: total_approved,
        urls_rejected: total_rejected,
        api_calls: total_api_calls,
        tokens_used: total_tokens,
        cost_usd,
    })
}

/// Fetch reference URL content for use in the scoring prompt
async fn fetch_reference_content(url: &str) -> Result<String> {
    let client = reqwest::Client::new();
    let resp = client
        .get(url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await?;
    let body = resp.text().await?;
    let doc = scraper::Html::parse_document(&body);

    let title = doc
        .select(&scraper::Selector::parse("title").unwrap())
        .next()
        .map(|e| e.text().collect::<String>())
        .unwrap_or_default();

    let body_text: String = doc
        .select(&scraper::Selector::parse("body").unwrap())
        .next()
        .map(|e| {
            e.text()
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();

    // Truncate to ~3000 chars
    let snippet: String = body_text.chars().take(3000).collect();
    Ok(format!("Title: {}\n\nContent:\n{}", title, snippet))
}

fn build_prompt(
    template: &str,
    reference_content: &str,
    batch: &[&UrlData],
    weights: &serde_json::Value,
) -> String {
    let relevancy_w = weights.get("relevancy").and_then(|v| v.as_i64()).unwrap_or(40);
    let quality_w = weights.get("quality").and_then(|v| v.as_i64()).unwrap_or(30);
    let authority_w = weights.get("authority").and_then(|v| v.as_i64()).unwrap_or(30);

    let urls_block: String = batch
        .iter()
        .enumerate()
        .map(|(i, u)| {
            format!(
                "{}. URL: {}\n   Title: {}\n   Meta: {}\n   H1: {}\n   H2s: {}\n   Schema: {}\n   Content: {}",
                i + 1,
                u.url,
                u.title.as_deref().unwrap_or("N/A"),
                u.meta_description.as_deref().unwrap_or("N/A"),
                u.h1.as_deref().unwrap_or("N/A"),
                u.h2s.as_ref().map(|v| v.join(", ")).unwrap_or_else(|| "N/A".into()),
                u.schema_types.as_ref().map(|v| v.join(", ")).unwrap_or_else(|| "N/A".into()),
                u.body_snippet.as_deref().unwrap_or("N/A"),
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    if !template.is_empty() {
        template
            .replace("{reference_url_content}", reference_content)
            .replace("{target_urls}", &urls_block)
            .replace("{relevancy_weight}", &relevancy_w.to_string())
            .replace("{quality_weight}", &quality_w.to_string())
            .replace("{authority_weight}", &authority_w.to_string())
            .replace("{batch_size}", &batch.len().to_string())
    } else {
        format!(
            r#"You are a content relevancy scoring system.

Reference Content:
{reference_content}

Target URLs to Score:
{urls_block}

Scoring Criteria:
1. Content Relevancy ({relevancy_w} points) - How related is this content to the reference?
2. Quality Signals ({quality_w} points) - Writing quality, depth, structure, freshness
3. Authority Indicators ({authority_w} points) - Domain authority signals, expertise, trustworthiness

For each URL, return a JSON array. Each element must have:
- "url": the URL
- "total_score": 0-100 (sum of three dimensions)
- "relevancy_score": 0-{relevancy_w}
- "quality_score": 0-{quality_w}
- "authority_score": 0-{authority_w}
- "reasoning": brief explanation

Return ONLY the JSON array, no other text."#
        )
    }
}

/// Parse scores from Claude's response text.
/// Tries to extract a JSON array from the response.
pub fn parse_scores(text: &str) -> Vec<UrlScore> {
    // Try direct parse
    if let Ok(scores) = serde_json::from_str::<Vec<UrlScore>>(text) {
        return scores;
    }

    // Try to find JSON array in text
    if let Some(start) = text.find('[') {
        if let Some(end) = text.rfind(']') {
            let json_str = &text[start..=end];
            if let Ok(scores) = serde_json::from_str::<Vec<UrlScore>>(json_str) {
                return scores;
            }
        }
    }

    tracing::warn!("Failed to parse scores from Claude response");
    vec![]
}

/// Schema pre-filtering: returns (passed, filtered) URL lists
#[allow(dead_code, private_interfaces)]
pub fn filter_by_schema(
    urls: &[UrlData],
    reject_schemas: &[String],
) -> (Vec<usize>, Vec<usize>) {
    let mut passed = Vec::new();
    let mut filtered = Vec::new();

    for (i, url) in urls.iter().enumerate() {
        let should_reject = url
            .schema_types
            .as_ref()
            .map(|types| types.iter().any(|t| reject_schemas.contains(t)))
            .unwrap_or(false);

        if should_reject {
            filtered.push(i);
        } else {
            passed.push(i);
        }
    }

    (passed, filtered)
}

/// Split a slice into batches of given size
#[allow(dead_code)]
pub fn batch_urls(count: usize, batch_size: usize) -> Vec<(usize, usize)> {
    let mut batches = Vec::new();
    let mut start = 0;
    while start < count {
        let end = (start + batch_size).min(count);
        batches.push((start, end));
        start = end;
    }
    batches
}
