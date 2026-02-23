//! Seed data generator: 15K realistic URLs across 500 domains,
//! 5 campaigns, and relevancy_checks with random scores.

use anyhow::Result;
use rand::Rng;
use sqlx::postgres::PgPoolOptions;
use std::time::Instant;

const TOTAL_URLS: usize = 15_000;
const NUM_DOMAINS: usize = 500;

const TLDS: &[&str] = &[".com", ".org", ".net", ".io", ".co", ".dev", ".tech", ".info", ".biz", ".us"];
const PREFIXES: &[&str] = &["blog", "news", "tech", "health", "finance", "travel", "food", "science", "sports", "arts",
    "media", "data", "cloud", "web", "digital", "smart", "fast", "open", "next", "pro"];
const WORDS: &[&str] = &["guide", "review", "tutorial", "analysis", "report", "update", "overview",
    "comparison", "deep-dive", "insights", "trends", "best-practices", "case-study",
    "how-to", "explained", "research", "benchmarks", "strategies", "tips", "resources"];
const PATHS: &[&str] = &["blog", "articles", "posts", "resources", "learn", "docs", "research", "news"];

const SCHEMA_DIST: &[(f64, &[&str])] = &[
    (0.15, &["Article"]),
    (0.15, &["BlogPosting"]),
    (0.15, &["Product"]),
    (0.10, &["LocalBusiness"]),
    (0.05, &["Organization"]),
    (0.05, &["JobPosting"]),
    (0.05, &["Article", "WebPage"]),
    (0.05, &["NewsArticle"]),
    (0.25, &[]),  // no schema
];

fn random_domain(rng: &mut impl Rng, idx: usize) -> String {
    let prefix = PREFIXES[idx % PREFIXES.len()];
    let suffix: u32 = rng.random_range(1u32..999);
    let tld = TLDS[rng.random_range(0usize..TLDS.len())];
    format!("{prefix}{suffix}{tld}")
}

fn random_title(rng: &mut impl Rng) -> String {
    let w1 = WORDS[rng.random_range(0usize..WORDS.len())];
    let w2 = WORDS[rng.random_range(0usize..WORDS.len())];
    let year = rng.random_range(2023i32..=2026);
    format!("The Complete {w1} to {w2} in {year}")
}

fn random_meta(rng: &mut impl Rng) -> String {
    let w = WORDS[rng.random_range(0usize..WORDS.len())];
    format!("An in-depth {w} covering the latest developments and expert recommendations for professionals.")
}

fn random_body(rng: &mut impl Rng) -> String {
    let mut body = String::with_capacity(1500);
    for _ in 0..50 {
        let w = WORDS[rng.random_range(0usize..WORDS.len())];
        body.push_str(w);
        body.push(' ');
        if rng.random_range(0i32..5) == 0 {
            body.push_str("with advanced techniques and modern approaches. ");
        }
    }
    body.truncate(1500);
    body
}

fn random_schema(rng: &mut impl Rng) -> Vec<String> {
    let r: f64 = rng.random_range(0.0f64..1.0);
    let mut cumulative = 0.0;
    for (prob, types) in SCHEMA_DIST {
        cumulative += prob;
        if r < cumulative {
            return types.iter().map(|s| s.to_string()).collect();
        }
    }
    vec![]
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let db_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let pool = PgPoolOptions::new().max_connections(10).connect(&db_url).await?;

    println!("🌱 Seeding {} URLs across {} domains...", TOTAL_URLS, NUM_DOMAINS);
    let start = Instant::now();

    let mut rng = rand::rng();

    // Generate domains
    let domains: Vec<String> = (0..NUM_DOMAINS).map(|i| random_domain(&mut rng, i)).collect();

    // Generate and insert URLs in batches
    let batch_size = 500;
    let mut total_inserted = 0u64;

    for batch_start in (0..TOTAL_URLS).step_by(batch_size) {
        let batch_end = (batch_start + batch_size).min(TOTAL_URLS);

        for i in batch_start..batch_end {
            let domain = &domains[i % NUM_DOMAINS];
            let path = PATHS[rng.random_range(0usize..PATHS.len())];
            let slug = WORDS[rng.random_range(0usize..WORDS.len())];
            let id: u32 = rng.random_range(1000u32..99999);
            let url = format!("https://{domain}/{path}/{slug}-{id}");

            let title = random_title(&mut rng);
            let meta = random_meta(&mut rng);
            let h1 = format!("{} - Expert Guide", WORDS[rng.random_range(0usize..WORDS.len())]);
            let h2s: Vec<String> = (0..rng.random_range(2usize..6))
                .map(|_| format!("Section: {}", WORDS[rng.random_range(0usize..WORDS.len())]))
                .collect();
            let body = random_body(&mut rng);
            let schema_types = random_schema(&mut rng);
            let status_code: i32 = if rng.random_range(0i32..100) < 95 { 200 } else { 404 };

            let result = sqlx::query(
                r#"INSERT INTO url_metadata (url, domain, title, meta_description, h1, h2s, body_snippet, schema_types, status_code, canonical_url)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $1)
                   ON CONFLICT (url) DO NOTHING"#,
            )
            .bind(&url)
            .bind(domain)
            .bind(&title)
            .bind(&meta)
            .bind(&h1)
            .bind(&h2s)
            .bind(&body)
            .bind(&schema_types)
            .bind(status_code)
            .execute(&pool)
            .await?;

            total_inserted += result.rows_affected();
        }

        print!("\r  Inserted {}/{}", batch_end, TOTAL_URLS);
    }

    println!("\n  ✅ {} URLs inserted in {:.2}s", total_inserted, start.elapsed().as_secs_f64());

    // Create 5 campaigns with varying sizes
    let campaign_sizes = [(100, "Small Batch (100)"), (500, "Medium Batch (500)"),
        (1000, "Large Batch (1K)"), (5000, "XL Batch (5K)"), (8400, "Max Batch (8.4K)")];

    println!("\n📊 Creating {} campaigns...", campaign_sizes.len());

    for (size, name) in &campaign_sizes {
        let campaign: (i32,) = sqlx::query_as(
            "INSERT INTO campaigns (name, reference_url, status, started_at, completed_at, duration_seconds, urls_processed, urls_approved, urls_rejected, claude_api_calls, tokens_used, estimated_cost_usd) VALUES ($1, 'https://example.com/reference', 'completed', NOW() - INTERVAL '1 hour', NOW(), $2, $3, $4, $5, $6, $7, $8) RETURNING id"
        )
        .bind(name)
        .bind(rng.random_range(60i32..3600))
        .bind(*size as i32)
        .bind((*size as f64 * 0.6) as i32)
        .bind((*size as f64 * 0.25) as i32)
        .bind((*size as f64 / 20.0).ceil() as i32)
        .bind((*size as f64 * 150.0) as i32)
        .bind(*size as f64 * 0.005)
        .fetch_one(&pool)
        .await?;

        let campaign_id = campaign.0;

        // Insert relevancy_checks with random scores
        let urls: Vec<(String,)> = sqlx::query_as(
            "SELECT url FROM url_metadata ORDER BY RANDOM() LIMIT $1"
        )
        .bind(*size as i64)
        .fetch_all(&pool)
        .await?;

        for (url,) in &urls {
            let total: i32 = rng.random_range(20i32..100);
            let relevancy: i32 = (total as f64 * 0.4) as i32;
            let quality: i32 = (total as f64 * 0.3) as i32;
            let authority: i32 = total - relevancy - quality;

            let _ = sqlx::query(
                "INSERT INTO relevancy_checks (campaign_id, target_url, total_score, relevancy_score, quality_score, authority_score, reasoning) VALUES ($1, $2, $3, $4, $5, $6, $7)"
            )
            .bind(campaign_id)
            .bind(url)
            .bind(total)
            .bind(relevancy)
            .bind(quality)
            .bind(authority)
            .bind(format!("Score: {}/100. Content relevancy is {}.", total, if total > 75 { "high" } else if total > 50 { "moderate" } else { "low" }))
            .execute(&pool)
            .await?;
        }

        println!("  ✅ Campaign '{}': {} URLs scored", name, urls.len());
    }

    // Summary stats
    let url_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM url_metadata").fetch_one(&pool).await?;
    let campaign_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM campaigns").fetch_one(&pool).await?;
    let check_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM relevancy_checks").fetch_one(&pool).await?;

    // Schema distribution
    println!("\n📈 Schema Distribution:");
    let schema_stats: Vec<(Option<String>, i64)> = sqlx::query_as(
        "SELECT unnest(schema_types) as st, COUNT(*) as cnt FROM url_metadata WHERE schema_types IS NOT NULL AND array_length(schema_types, 1) > 0 GROUP BY st ORDER BY cnt DESC LIMIT 10"
    ).fetch_all(&pool).await?;

    for (schema, count) in &schema_stats {
        println!("  {}: {}", schema.as_deref().unwrap_or("(empty)"), count);
    }

    let no_schema: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM url_metadata WHERE schema_types IS NULL OR array_length(schema_types, 1) IS NULL"
    ).fetch_one(&pool).await?;
    println!("  (no schema): {}", no_schema.0);

    println!("\n✅ Seed complete:");
    println!("  URLs:             {}", url_count.0);
    println!("  Campaigns:        {}", campaign_count.0);
    println!("  Relevancy Checks: {}", check_count.0);
    println!("  Time:             {:.2}s", start.elapsed().as_secs_f64());

    Ok(())
}
