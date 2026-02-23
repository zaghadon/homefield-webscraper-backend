use axum::{extract::{Path, State}, Json};
use sqlx::PgPool;

pub async fn list(
    State(pool): State<PgPool>,
) -> Json<serde_json::Value> {
    let configs = sqlx::query_as::<_, crate::models::SystemConfig>(
        "SELECT * FROM system_config ORDER BY config_key"
    )
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    Json(serde_json::json!({"data": configs}))
}

pub async fn get(
    State(pool): State<PgPool>,
    Path(key): Path<String>,
) -> Json<serde_json::Value> {
    let config = sqlx::query_as::<_, crate::models::SystemConfig>(
        "SELECT * FROM system_config WHERE config_key = $1"
    )
    .bind(&key)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    Json(serde_json::json!({"data": config}))
}

#[derive(serde::Deserialize)]
pub struct UpsertConfig {
    pub key: String,
    pub value: serde_json::Value,
    pub description: Option<String>,
}

pub async fn upsert(
    State(pool): State<PgPool>,
    Json(payload): Json<UpsertConfig>,
) -> Json<serde_json::Value> {
    let result = sqlx::query(
        "INSERT INTO system_config (config_key, config_value, description, updated_at) \
         VALUES ($1, $2, $3, NOW()) \
         ON CONFLICT (config_key) DO UPDATE SET config_value = $2, description = COALESCE($3, system_config.description), updated_at = NOW()"
    )
    .bind(&payload.key)
    .bind(&payload.value)
    .bind(&payload.description)
    .execute(&pool)
    .await;

    match result {
        Ok(_) => Json(serde_json::json!({"status": "saved"})),
        Err(e) => Json(serde_json::json!({"error": e.to_string()})),
    }
}
