use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct UrlMetadata {
    pub id: i32,
    pub url: String,
    pub domain: Option<String>,
    pub title: Option<String>,
    pub meta_description: Option<String>,
    pub h1: Option<String>,
    pub h2s: Option<Vec<String>>,
    pub body_snippet: Option<String>,
    pub schema_types: Option<Vec<String>>,
    pub status_code: Option<i32>,
    pub canonical_url: Option<String>,
    pub first_crawled_at: DateTime<Utc>,
    pub last_crawled_at: DateTime<Utc>,
    pub crawl_count: i32,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Campaign {
    pub id: i32,
    pub name: String,
    pub reference_url: Option<String>,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub duration_seconds: Option<i32>,
    pub urls_processed: Option<i32>,
    pub urls_approved: Option<i32>,
    pub urls_rejected: Option<i32>,
    pub claude_api_calls: Option<i32>,
    pub tokens_used: Option<i32>,
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct RelevancyCheck {
    pub id: i32,
    pub campaign_id: i32,
    pub target_url: String,
    pub total_score: Option<i32>,
    pub relevancy_score: Option<i32>,
    pub quality_score: Option<i32>,
    pub authority_score: Option<i32>,
    pub reasoning: Option<String>,
    pub checked_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct SystemConfig {
    pub id: i32,
    pub config_key: String,
    pub config_value: serde_json::Value,
    pub description: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Job {
    pub id: Uuid,
    pub job_type: String,
    pub campaign_id: Option<i32>,
    pub payload: serde_json::Value,
    pub status: String,
    pub priority: i32,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    pub retry_count: i32,
}
