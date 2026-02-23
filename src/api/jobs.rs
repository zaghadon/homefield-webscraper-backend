use axum::{extract::{Path, Query, State}, Json};
use serde::Deserialize;
use sqlx::PgPool;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct ListParams {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub status: Option<String>,
    pub job_type: Option<String>,
}

pub async fn list(
    State(pool): State<PgPool>,
    Query(params): Query<ListParams>,
) -> Json<serde_json::Value> {
    let per_page = params.per_page.unwrap_or(50).min(200);
    let offset = (params.page.unwrap_or(1) - 1) * per_page;

    let jobs = sqlx::query_as::<_, crate::models::Job>(
        "SELECT * FROM jobs ORDER BY created_at DESC LIMIT $1 OFFSET $2"
    )
    .bind(per_page)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    Json(serde_json::json!({"data": jobs}))
}

pub async fn get(
    State(pool): State<PgPool>,
    Path(id): Path<uuid::Uuid>,
) -> Json<serde_json::Value> {
    let job = sqlx::query_as::<_, crate::models::Job>(
        "SELECT * FROM jobs WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    Json(serde_json::json!({"data": job}))
}

pub async fn cancel(
    State(pool): State<PgPool>,
    Path(id): Path<uuid::Uuid>,
) -> Json<serde_json::Value> {
    let _ = sqlx::query(
        "UPDATE jobs SET status = 'cancelled' WHERE id = $1 AND status IN ('pending', 'running')"
    )
    .bind(id)
    .execute(&pool)
    .await;

    Json(serde_json::json!({"status": "cancelled"}))
}
