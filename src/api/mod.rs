use axum::{Router, routing::{get, post}, extract::State, Json};
use serde::Deserialize;
use sqlx::PgPool;

mod campaigns;
mod config;
mod crawl;
mod jobs;
mod urls;

pub fn router() -> Router<PgPool> {
    Router::new()
        // Health
        .route("/health", get(health))
        // Campaigns
        .route("/campaigns", get(campaigns::list).post(campaigns::create))
        .route("/campaigns/{id}", get(campaigns::get).put(campaigns::update).delete(campaigns::delete))
        .route("/campaigns/{id}/start", post(campaigns::start))
        .route("/campaigns/{id}/results", get(campaigns::results))
        // URLs
        .route("/urls", get(urls::list).post(urls::bulk_import))
        .route("/urls/{id}", get(urls::get).delete(urls::delete))
        .route("/urls/export", get(urls::export_csv))
        // Config
        .route("/config", get(config::list).post(config::upsert))
        .route("/config/{key}", get(config::get))
        // Jobs / Queue
        .route("/jobs", get(jobs::list))
        .route("/jobs/{id}", get(jobs::get))
        .route("/jobs/{id}/cancel", post(jobs::cancel))
        // Stats
        .route("/stats/dashboard", get(stats_dashboard))
        .route("/stats/costs", get(stats_costs))
        // Schema / DB management
        .route("/schema/columns", get(schema_columns).post(add_column))
        // Refresh stale
        .route("/urls/refresh-stale", post(refresh_stale))
}

async fn health() -> &'static str {
    "ok"
}

async fn stats_dashboard(State(pool): State<PgPool>) -> Json<serde_json::Value> {
    let urls_today: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM url_metadata WHERE last_crawled_at >= CURRENT_DATE"
    ).fetch_one(&pool).await.unwrap_or((0,));

    let active_campaigns: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM campaigns WHERE status = 'running'"
    ).fetch_one(&pool).await.unwrap_or((0,));

    let today_cost: (Option<f64>,) = sqlx::query_as(
        "SELECT SUM(estimated_cost_usd) FROM campaigns WHERE completed_at >= CURRENT_DATE"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let approval_stats: (Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT SUM(urls_approved), SUM(urls_processed) FROM campaigns WHERE urls_processed > 0"
    ).fetch_one(&pool).await.unwrap_or((None, None));

    let approval_rate = match (approval_stats.0, approval_stats.1) {
        (Some(approved), Some(processed)) if processed > 0 => {
            (approved as f64 / processed as f64) * 100.0
        }
        _ => 0.0,
    };

    let week_cost: (Option<f64>,) = sqlx::query_as(
        "SELECT SUM(estimated_cost_usd) FROM campaigns WHERE completed_at >= CURRENT_DATE - INTERVAL '7 days'"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let month_cost: (Option<f64>,) = sqlx::query_as(
        "SELECT SUM(estimated_cost_usd) FROM campaigns WHERE completed_at >= CURRENT_DATE - INTERVAL '30 days'"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let month_processed: (Option<i64>,) = sqlx::query_as(
        "SELECT SUM(urls_processed) FROM campaigns WHERE completed_at >= CURRENT_DATE - INTERVAL '30 days'"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let cost_per_url = match (month_cost.0, month_processed.0) {
        (Some(cost), Some(processed)) if processed > 0 => cost / processed as f64,
        _ => 0.0,
    };

    let job_stats: (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE status = 'failed'), COUNT(*) FROM jobs"
    ).fetch_one(&pool).await.unwrap_or((0, 0));

    let error_rate = if job_stats.1 > 0 {
        (job_stats.0 as f64 / job_stats.1 as f64) * 100.0
    } else {
        0.0
    };

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct RecentCampaign {
        id: i32,
        name: String,
        status: String,
        urls_processed: Option<i32>,
        created_at: chrono::DateTime<chrono::Utc>,
    }

    let recent_campaigns: Vec<RecentCampaign> = sqlx::query_as(
        "SELECT id, name, status, urls_processed, created_at FROM campaigns ORDER BY created_at DESC LIMIT 5"
    ).fetch_all(&pool).await.unwrap_or_default();

    Json(serde_json::json!({
        "urls_today": urls_today.0,
        "active_campaigns": active_campaigns.0,
        "today_cost": today_cost.0.unwrap_or(0.0),
        "approval_rate": (approval_rate * 10.0).round() / 10.0,
        "week_cost": week_cost.0.unwrap_or(0.0),
        "month_cost": month_cost.0.unwrap_or(0.0),
        "cost_per_url": (cost_per_url * 10000.0).round() / 10000.0,
        "error_rate": (error_rate * 10.0).round() / 10.0,
        "recent_campaigns": recent_campaigns,
    }))
}

async fn stats_costs(State(pool): State<PgPool>) -> Json<serde_json::Value> {
    let today: (Option<f64>,) = sqlx::query_as(
        "SELECT SUM(estimated_cost_usd) FROM campaigns WHERE completed_at >= CURRENT_DATE"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let week: (Option<f64>,) = sqlx::query_as(
        "SELECT SUM(estimated_cost_usd) FROM campaigns WHERE completed_at >= CURRENT_DATE - INTERVAL '7 days'"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let month: (Option<f64>,) = sqlx::query_as(
        "SELECT SUM(estimated_cost_usd) FROM campaigns WHERE completed_at >= CURRENT_DATE - INTERVAL '30 days'"
    ).fetch_one(&pool).await.unwrap_or((None,));

    let totals: (Option<i64>, Option<i64>, Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT SUM(urls_processed), SUM(urls_approved), SUM(claude_api_calls), SUM(tokens_used) FROM campaigns"
    ).fetch_one(&pool).await.unwrap_or((None, None, None, None));

    let processed = totals.0.unwrap_or(0);
    let approved = totals.1.unwrap_or(0);
    let month_cost = month.0.unwrap_or(0.0);

    let cost_per_url = if processed > 0 { month_cost / processed as f64 } else { 0.0 };
    let cost_per_approved = if approved > 0 { month_cost / approved as f64 } else { 0.0 };

    Json(serde_json::json!({
        "today_spend": today.0.unwrap_or(0.0),
        "week_spend": week.0.unwrap_or(0.0),
        "month_spend": month_cost,
        "cost_per_url": (cost_per_url * 10000.0).round() / 10000.0,
        "cost_per_approved_url": (cost_per_approved * 10000.0).round() / 10000.0,
        "total_api_calls": totals.2.unwrap_or(0),
        "total_tokens": totals.3.unwrap_or(0),
    }))
}

async fn schema_columns(State(pool): State<PgPool>) -> Json<serde_json::Value> {
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct ColumnInfo {
        column_name: Option<String>,
        data_type: Option<String>,
        is_nullable: Option<String>,
    }

    let columns: Vec<ColumnInfo> = sqlx::query_as(
        "SELECT column_name, data_type, is_nullable FROM information_schema.columns WHERE table_name = 'url_metadata' ORDER BY ordinal_position"
    ).fetch_all(&pool).await.unwrap_or_default();

    Json(serde_json::json!(columns))
}

#[derive(Debug, Deserialize)]
struct AddColumnRequest {
    name: String,
    data_type: String,
    default_value: Option<String>,
}

async fn add_column(
    State(pool): State<PgPool>,
    Json(payload): Json<AddColumnRequest>,
) -> Json<serde_json::Value> {
    // Validate column name
    let name = &payload.name;
    if name.is_empty() || name.len() > 63 {
        return Json(serde_json::json!({"error": "Column name must be 1-63 characters"}));
    }
    if name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        return Json(serde_json::json!({"error": "Column name must not start with a number"}));
    }
    if !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Json(serde_json::json!({"error": "Column name must contain only lowercase letters, digits, and underscores"}));
    }

    let reserved = ["id", "url", "domain", "title", "meta_description", "h1", "h2s",
        "body_snippet", "schema_types", "status_code", "canonical_url",
        "first_crawled_at", "last_crawled_at", "crawl_count"];
    if reserved.contains(&name.as_str()) {
        return Json(serde_json::json!({"error": "Cannot use a reserved column name"}));
    }

    let pg_type = match payload.data_type.as_str() {
        "boolean" => "BOOLEAN",
        "text" => "TEXT",
        "integer" => "INTEGER",
        "float" => "DOUBLE PRECISION",
        _ => {
            return Json(serde_json::json!({"error": "Invalid data_type. Use: boolean, text, integer, float"}));
        }
    };

    let default_clause = payload.default_value
        .as_ref()
        .map(|v| format!(" DEFAULT {}", v))
        .unwrap_or_default();

    let sql = format!(
        "ALTER TABLE url_metadata ADD COLUMN \"{}\" {}{}",
        name, pg_type, default_clause
    );

    match sqlx::query(&sql).execute(&pool).await {
        Ok(_) => Json(serde_json::json!({"status": "ok", "column": name, "type": pg_type})),
        Err(e) => Json(serde_json::json!({"error": e.to_string()})),
    }
}

async fn refresh_stale(State(pool): State<PgPool>) -> Json<serde_json::Value> {
    match crate::crawler::refresh_stale_urls(&pool).await {
        Ok(count) => Json(serde_json::json!({"refreshed": count})),
        Err(e) => Json(serde_json::json!({"error": e.to_string()})),
    }
}
