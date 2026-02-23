//! Integration tests for API endpoints.
//! Requires a running PostgreSQL database (relevance_engine_test).
//! Run: DATABASE_URL=postgres://localhost:5434/relevance_engine_test cargo test

use reqwest::Client;
use serde_json::Value;

const BASE: &str = "http://localhost:3001/api";

fn client() -> Client {
    Client::new()
}

// ── Health ──────────────────────────────────────────

#[tokio::test]
async fn test_health() {
    let resp = client().get(format!("{BASE}/health")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "ok");
}

#[tokio::test]
async fn test_root_endpoint() {
    let resp = client()
        .get("http://localhost:3001/")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["service"], "relevance-engine");
    assert!(body["endpoints"].is_object());
}

// ── Campaigns ───────────────────────────────────────

#[tokio::test]
async fn test_campaign_crud() {
    let c = client();

    // Create
    let resp = c
        .post(format!("{BASE}/campaigns"))
        .json(&serde_json::json!({
            "name": "Test Campaign CRUD",
            "reference_url": "https://example.com",
            "urls": ["https://httpbin.org/html", "https://httpbin.org/robots.txt"]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"]["id"].is_number());
    let id = body["data"]["id"].as_i64().unwrap();

    // Get
    let resp = c.get(format!("{BASE}/campaigns/{id}")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["name"], "Test Campaign CRUD");

    // List
    let resp = c.get(format!("{BASE}/campaigns")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"].is_array());
    assert!(body["total"].as_i64().unwrap() >= 1);

    // Update
    let resp = c
        .put(format!("{BASE}/campaigns/{id}"))
        .json(&serde_json::json!({"name": "Updated Campaign"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Verify update
    let resp = c.get(format!("{BASE}/campaigns/{id}")).send().await.unwrap();
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["name"], "Updated Campaign");

    // Delete
    let resp = c.delete(format!("{BASE}/campaigns/{id}")).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    // Verify gone
    let resp = c.get(format!("{BASE}/campaigns/{id}")).send().await.unwrap();
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"].is_null());
}

#[tokio::test]
async fn test_campaign_start_creates_job() {
    let c = client();

    let resp = c
        .post(format!("{BASE}/campaigns"))
        .json(&serde_json::json!({
            "name": "Start Test",
            "urls": []
        }))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    let id = body["data"]["id"].as_i64().unwrap();

    let resp = c
        .post(format!("{BASE}/campaigns/{id}/start"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["status"], "queued");

    // Verify campaign status
    let resp = c.get(format!("{BASE}/campaigns/{id}")).send().await.unwrap();
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["status"], "queued");

    // Cleanup
    let _ = c.delete(format!("{BASE}/campaigns/{id}")).send().await;
}

#[tokio::test]
async fn test_campaign_results() {
    let c = client();

    let resp = c
        .post(format!("{BASE}/campaigns"))
        .json(&serde_json::json!({"name": "Results Test", "urls": []}))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    let id = body["data"]["id"].as_i64().unwrap();

    let resp = c
        .get(format!("{BASE}/campaigns/{id}/results"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"].is_array());

    let _ = c.delete(format!("{BASE}/campaigns/{id}")).send().await;
}

// ── URLs ────────────────────────────────────────────

#[tokio::test]
async fn test_url_bulk_import_and_dedup() {
    let c = client();

    let urls = vec![
        "https://test-dedup-1.example.com/page1",
        "https://test-dedup-1.example.com/page2",
        "https://test-dedup-1.example.com/page1", // duplicate
    ];

    let resp = c
        .post(format!("{BASE}/urls"))
        .json(&serde_json::json!({"urls": urls}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["total"], 3);
    // imported should be <= 2 (dedup)
    assert!(body["imported"].as_i64().unwrap() <= 2);

    // Import same URLs again
    let resp = c
        .post(format!("{BASE}/urls"))
        .json(&serde_json::json!({"urls": urls}))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["imported"], 0); // all duplicates
}

#[tokio::test]
async fn test_url_list_and_get() {
    let c = client();

    let resp = c.get(format!("{BASE}/urls?page=1&per_page=5")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"].is_array());
    assert!(body["total"].is_number());
}

#[tokio::test]
async fn test_url_export_csv() {
    let c = client();
    let resp = c.get(format!("{BASE}/urls/export")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let text = resp.text().await.unwrap();
    assert!(text.starts_with("id,url,domain"));
}

// ── Config ──────────────────────────────────────────

#[tokio::test]
async fn test_config_upsert_and_get() {
    let c = client();

    // Upsert
    let resp = c
        .post(format!("{BASE}/config"))
        .json(&serde_json::json!({
            "key": "test_config_key",
            "value": {"foo": "bar"},
            "description": "Test config"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Get
    let resp = c.get(format!("{BASE}/config/test_config_key")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["config_value"]["foo"], "bar");

    // List
    let resp = c.get(format!("{BASE}/config")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"].is_array());
}

#[tokio::test]
async fn test_config_immediate_update() {
    let c = client();

    c.post(format!("{BASE}/config"))
        .json(&serde_json::json!({
            "key": "scoring_weights",
            "value": {"relevancy": 50, "quality": 25, "authority": 25}
        }))
        .send()
        .await
        .unwrap();

    let resp = c
        .get(format!("{BASE}/config/scoring_weights"))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["config_value"]["relevancy"], 50);

    // Restore default
    c.post(format!("{BASE}/config"))
        .json(&serde_json::json!({
            "key": "scoring_weights",
            "value": {"relevancy": 40, "quality": 30, "authority": 30}
        }))
        .send()
        .await
        .unwrap();
}

// ── Jobs ────────────────────────────────────────────

#[tokio::test]
async fn test_job_list() {
    let c = client();
    let resp = c.get(format!("{BASE}/jobs")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body["data"].is_array());
}

// ── Stats ───────────────────────────────────────────

#[tokio::test]
async fn test_stats_dashboard_structure() {
    let c = client();
    let resp = c.get(format!("{BASE}/stats/dashboard")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();

    // Verify all expected fields exist
    assert!(body["urls_today"].is_number());
    assert!(body["active_campaigns"].is_number());
    assert!(body["today_cost"].is_number());
    assert!(body["approval_rate"].is_number());
    assert!(body["week_cost"].is_number());
    assert!(body["month_cost"].is_number());
    assert!(body["cost_per_url"].is_number());
    assert!(body["error_rate"].is_number());
    assert!(body["recent_campaigns"].is_array());
}

#[tokio::test]
async fn test_stats_costs_structure() {
    let c = client();
    let resp = c.get(format!("{BASE}/stats/costs")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();

    assert!(body["today_spend"].is_number());
    assert!(body["week_spend"].is_number());
    assert!(body["month_spend"].is_number());
    assert!(body["cost_per_url"].is_number());
    assert!(body["cost_per_approved_url"].is_number());
    assert!(body["total_api_calls"].is_number());
    assert!(body["total_tokens"].is_number());
}

// ── Schema Management ───────────────────────────────

#[tokio::test]
async fn test_schema_columns_list() {
    let c = client();
    let resp = c.get(format!("{BASE}/schema/columns")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert!(body.is_array());

    // Should have standard columns
    let columns: Vec<&str> = body
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["column_name"].as_str())
        .collect();
    assert!(columns.contains(&"url"));
    assert!(columns.contains(&"domain"));
    assert!(columns.contains(&"title"));
}

#[tokio::test]
async fn test_add_column_valid() {
    let c = client();
    let resp = c
        .post(format!("{BASE}/schema/columns"))
        .json(&serde_json::json!({
            "name": "test_custom_col",
            "data_type": "boolean",
            "default_value": "false"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    // Either success or already exists
    assert!(body["status"] == "ok" || body["error"].is_string());
}

#[tokio::test]
async fn test_add_column_invalid_name() {
    let c = client();

    // Starts with number
    let resp = c
        .post(format!("{BASE}/schema/columns"))
        .json(&serde_json::json!({"name": "1bad", "data_type": "text"}))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].is_string());

    // Contains uppercase
    let resp = c
        .post(format!("{BASE}/schema/columns"))
        .json(&serde_json::json!({"name": "BadName", "data_type": "text"}))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].is_string());

    // Reserved name
    let resp = c
        .post(format!("{BASE}/schema/columns"))
        .json(&serde_json::json!({"name": "url", "data_type": "text"}))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn test_add_column_invalid_type() {
    let c = client();
    let resp = c
        .post(format!("{BASE}/schema/columns"))
        .json(&serde_json::json!({"name": "test_col_bad_type", "data_type": "varchar"}))
        .send()
        .await
        .unwrap();
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].is_string());
}
