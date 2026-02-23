use axum::{extract::{Path, Query, State}, Json};
use serde::Deserialize;
use sqlx::PgPool;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct ListParams {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateCampaign {
    pub name: String,
    pub reference_url: Option<String>,
    pub urls: Vec<String>,
}

pub async fn list(
    State(pool): State<PgPool>,
    Query(params): Query<ListParams>,
) -> Json<serde_json::Value> {
    let per_page = params.per_page.unwrap_or(20).min(100);
    let offset = (params.page.unwrap_or(1) - 1) * per_page;

    let campaigns = sqlx::query_as::<_, crate::models::Campaign>(
        "SELECT * FROM campaigns ORDER BY created_at DESC LIMIT $1 OFFSET $2"
    )
    .bind(per_page)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM campaigns")
        .fetch_one(&pool)
        .await
        .unwrap_or((0,));

    Json(serde_json::json!({
        "data": campaigns,
        "total": total.0,
        "page": params.page.unwrap_or(1),
        "per_page": per_page,
    }))
}

pub async fn create(
    State(pool): State<PgPool>,
    Json(payload): Json<CreateCampaign>,
) -> Json<serde_json::Value> {
    let campaign = sqlx::query_as::<_, crate::models::Campaign>(
        "INSERT INTO campaigns (name, reference_url, status) VALUES ($1, $2, 'pending') RETURNING *"
    )
    .bind(&payload.name)
    .bind(&payload.reference_url)
    .fetch_one(&pool)
    .await;

    match campaign {
        Ok(c) => {
            // Queue URL import + crawl job
            if !payload.urls.is_empty() {
                let _ = sqlx::query(
                    "INSERT INTO jobs (id, job_type, campaign_id, payload, status, priority) VALUES ($1, 'import_urls', $2, $3, 'pending', 5)"
                )
                .bind(uuid::Uuid::new_v4())
                .bind(c.id)
                .bind(serde_json::json!({ "urls": payload.urls }))
                .execute(&pool)
                .await;
            }
            Json(serde_json::json!({"data": c}))
        }
        Err(e) => Json(serde_json::json!({"error": e.to_string()})),
    }
}

pub async fn get(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
) -> Json<serde_json::Value> {
    let campaign = sqlx::query_as::<_, crate::models::Campaign>(
        "SELECT * FROM campaigns WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    Json(serde_json::json!({"data": campaign}))
}

pub async fn update(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
    Json(payload): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let name = payload.get("name").and_then(|v| v.as_str());
    let reference_url = payload.get("reference_url").and_then(|v| v.as_str());

    let result = sqlx::query(
        "UPDATE campaigns SET name = COALESCE($1, name), reference_url = COALESCE($2, reference_url) WHERE id = $3"
    )
    .bind(name)
    .bind(reference_url)
    .bind(id)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Json(serde_json::json!({"status": "updated"})),
        Err(e) => Json(serde_json::json!({"error": e.to_string()})),
    }
}

pub async fn delete(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
) -> Json<serde_json::Value> {
    let _ = sqlx::query("DELETE FROM campaigns WHERE id = $1").bind(id).execute(&pool).await;
    Json(serde_json::json!({"status": "deleted"}))
}

pub async fn start(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
) -> Json<serde_json::Value> {
    // Queue the campaign processing job
    let _ = sqlx::query(
        "INSERT INTO jobs (id, job_type, campaign_id, payload, status, priority) VALUES ($1, 'process_campaign', $2, '{}', 'pending', 10)"
    )
    .bind(uuid::Uuid::new_v4())
    .bind(id)
    .execute(&pool)
    .await;

    let _ = sqlx::query("UPDATE campaigns SET status = 'queued', started_at = NOW() WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await;

    Json(serde_json::json!({"status": "queued"}))
}

pub async fn results(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
    Query(params): Query<ListParams>,
) -> Json<serde_json::Value> {
    let per_page = params.per_page.unwrap_or(50).min(500);
    let offset = (params.page.unwrap_or(1) - 1) * per_page;

    let results = sqlx::query_as::<_, crate::models::RelevancyCheck>(
        "SELECT * FROM relevancy_checks WHERE campaign_id = $1 ORDER BY total_score DESC NULLS LAST LIMIT $2 OFFSET $3"
    )
    .bind(id)
    .bind(per_page)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    Json(serde_json::json!({"data": results}))
}
