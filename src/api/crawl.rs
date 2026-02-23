use axum::{extract::State, Json};
use sqlx::PgPool;

#[allow(dead_code)]
pub async fn trigger_crawl(
    State(pool): State<PgPool>,
    Json(payload): Json<CrawlRequest>,
) -> Json<serde_json::Value> {
    let job_id = uuid::Uuid::new_v4();

    let _ = sqlx::query(
        "INSERT INTO jobs (id, job_type, campaign_id, payload, status, priority) VALUES ($1, 'crawl', $2, $3, 'pending', 5)"
    )
    .bind(job_id)
    .bind(payload.campaign_id)
    .bind(serde_json::json!({ "urls": payload.urls }))
    .execute(&pool)
    .await;

    Json(serde_json::json!({"job_id": job_id, "status": "queued"}))
}

#[derive(serde::Deserialize)]
#[allow(dead_code)]
pub struct CrawlRequest {
    pub campaign_id: Option<i32>,
    pub urls: Vec<String>,
}
