use axum::{extract::{Path, Query, State}, Json};
use serde::Deserialize;
use sqlx::PgPool;

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct ListParams {
    pub page: Option<i64>,
    pub per_page: Option<i64>,
    pub domain: Option<String>,
}

pub async fn list(
    State(pool): State<PgPool>,
    Query(params): Query<ListParams>,
) -> Json<serde_json::Value> {
    let per_page = params.per_page.unwrap_or(50).min(500);
    let offset = (params.page.unwrap_or(1) - 1) * per_page;

    let urls = sqlx::query_as::<_, crate::models::UrlMetadata>(
        "SELECT * FROM url_metadata ORDER BY last_crawled_at DESC LIMIT $1 OFFSET $2"
    )
    .bind(per_page)
    .bind(offset)
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM url_metadata")
        .fetch_one(&pool)
        .await
        .unwrap_or((0,));

    Json(serde_json::json!({
        "data": urls,
        "total": total.0,
        "page": params.page.unwrap_or(1),
        "per_page": per_page,
    }))
}

pub async fn get(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
) -> Json<serde_json::Value> {
    let url = sqlx::query_as::<_, crate::models::UrlMetadata>(
        "SELECT * FROM url_metadata WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(&pool)
    .await
    .unwrap_or(None);

    Json(serde_json::json!({"data": url}))
}

#[derive(Debug, Deserialize)]
pub struct BulkImport {
    pub urls: Vec<String>,
}

pub async fn bulk_import(
    State(pool): State<PgPool>,
    Json(payload): Json<BulkImport>,
) -> Json<serde_json::Value> {
    let mut imported = 0;
    for url in &payload.urls {
        let domain: Option<String> = url::Url::parse(url)
            .ok()
            .and_then(|u: url::Url| u.host_str().map(|s: &str| s.to_string()));

        let result = sqlx::query(
            "INSERT INTO url_metadata (url, domain) VALUES ($1, $2) ON CONFLICT (url) DO NOTHING"
        )
        .bind(url)
        .bind(&domain)
        .execute(&pool)
        .await;

        if let Ok(r) = result {
            imported += r.rows_affected();
        }
    }

    Json(serde_json::json!({"imported": imported, "total": payload.urls.len()}))
}

pub async fn delete(
    State(pool): State<PgPool>,
    Path(id): Path<i32>,
) -> Json<serde_json::Value> {
    let _ = sqlx::query("DELETE FROM url_metadata WHERE id = $1").bind(id).execute(&pool).await;
    Json(serde_json::json!({"status": "deleted"}))
}

pub async fn export_csv(
    State(pool): State<PgPool>,
) -> String {
    let urls = sqlx::query_as::<_, crate::models::UrlMetadata>(
        "SELECT * FROM url_metadata ORDER BY id LIMIT 100000"
    )
    .fetch_all(&pool)
    .await
    .unwrap_or_default();

    let mut csv = String::from("id,url,domain,title,status_code,last_crawled_at\n");
    for u in urls {
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            u.id,
            u.url,
            u.domain.unwrap_or_default(),
            u.title.unwrap_or_default().replace(',', ";"),
            u.status_code.unwrap_or(0),
            u.last_crawled_at,
        ));
    }
    csv
}
