//! Tests for the crawler module.
//! These test HTML extraction logic and concurrent crawling.

use relevance_engine::scorer;

// ── HTML Extraction ─────────────────────────────────

#[test]
fn test_parse_scores_valid_json() {
    let json = r#"[
        {"url": "https://a.com", "total_score": 85, "relevancy_score": 35, "quality_score": 25, "authority_score": 25, "reasoning": "Good"},
        {"url": "https://b.com", "total_score": 42, "relevancy_score": 15, "quality_score": 12, "authority_score": 15, "reasoning": "Low relevancy"}
    ]"#;
    let scores = scorer::parse_scores(json);
    assert_eq!(scores.len(), 2);
    assert_eq!(scores[0].total_score, 85);
    assert_eq!(scores[1].total_score, 42);
}

#[test]
fn test_parse_scores_with_surrounding_text() {
    let text = r#"Here are the scores:
    [{"url": "https://c.com", "total_score": 70, "reasoning": "Decent"}]
    That's the result."#;
    let scores = scorer::parse_scores(text);
    assert_eq!(scores.len(), 1);
    assert_eq!(scores[0].total_score, 70);
}

#[test]
fn test_parse_scores_invalid() {
    let scores = scorer::parse_scores("This is not JSON at all");
    assert!(scores.is_empty());
}

#[test]
fn test_batch_urls_exact() {
    let batches = scorer::batch_urls(20, 20);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0], (0, 20));
}

#[test]
fn test_batch_urls_remainder() {
    let batches = scorer::batch_urls(55, 20);
    assert_eq!(batches.len(), 3);
    assert_eq!(batches[0], (0, 20));
    assert_eq!(batches[1], (20, 40));
    assert_eq!(batches[2], (40, 55));
}

#[test]
fn test_batch_urls_empty() {
    let batches = scorer::batch_urls(0, 20);
    assert!(batches.is_empty());
}

#[test]
fn test_batch_urls_smaller_than_batch() {
    let batches = scorer::batch_urls(5, 20);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0], (0, 5));
}
