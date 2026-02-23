//! Stress test and benchmarking suite for the Relevance Engine.
//! Outputs results to experiments/results.json.

use anyhow::Result;
use rand::Rng;
use serde::Serialize;
use sqlx::postgres::PgPoolOptions;
use std::time::Instant;
use tokio::task::JoinSet;

#[derive(Debug, Serialize)]
struct BenchmarkResults {
    bulk_insert: Vec<BenchResult>,
    queries: Vec<BenchResult>,
    concurrent_api: ConcurrentResult,
    crawl_throughput: Vec<CrawlResult>,
    schema_filtering: SchemaFilterResult,
}

#[derive(Debug, Serialize)]
struct BenchResult {
    label: String,
    count: usize,
    duration_ms: f64,
    ops_per_sec: f64,
}

#[derive(Debug, Serialize)]
struct ConcurrentResult {
    concurrent_clients: usize,
    total_requests: usize,
    duration_ms: f64,
    requests_per_sec: f64,
    errors: usize,
}

#[derive(Debug, Serialize)]
struct CrawlResult {
    concurrency: usize,
    urls_count: usize,
    duration_ms: f64,
    urls_per_sec: f64,
}

#[derive(Debug, Serialize)]
struct SchemaFilterResult {
    total_urls: usize,
    filtered_count: usize,
    passed_count: usize,
    filter_rate_pct: f64,
    duration_ms: f64,
}

const API_BASE: &str = "http://localhost:3001/api";

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let db_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let pool = PgPoolOptions::new().max_connections(20).connect(&db_url).await?;

    println!("🚀 Relevance Engine Stress Test\n");
    println!("{}", "=".repeat(60));

    // Phase 1: Bulk Insert Benchmarks
    println!("\n📝 Phase 1: Bulk Insert Benchmarks");
    let bulk_results = bench_bulk_inserts(&pool).await?;

    // Phase 2: Query Benchmarks
    println!("\n🔍 Phase 2: Query Benchmarks");
    let query_results = bench_queries(&pool).await?;

    // Phase 3: Concurrent API Requests
    println!("\n🌐 Phase 3: Concurrent API Requests (50 clients)");
    let concurrent_result = bench_concurrent_api(50, 500).await?;

    // Phase 4: Crawl Throughput
    println!("\n🕷️  Phase 4: Crawl Throughput Simulation");
    let crawl_results = bench_crawl_throughput().await?;

    // Phase 5: Schema Filtering
    println!("\n🏷️  Phase 5: Schema Filtering Benchmark");
    let schema_result = bench_schema_filtering(&pool).await?;

    // Write results
    let results = BenchmarkResults {
        bulk_insert: bulk_results,
        queries: query_results,
        concurrent_api: concurrent_result,
        crawl_throughput: crawl_results,
        schema_filtering: schema_result,
    };

    let json = serde_json::to_string_pretty(&results)?;
    let results_path = std::path::Path::new("experiments/results.json");
    std::fs::write(results_path, &json)?;
    println!("\n✅ Results written to experiments/results.json");

    // Print summary
    println!("\n{}", "=".repeat(60));
    println!("📊 SUMMARY");
    println!("{}", "=".repeat(60));
    for r in &results.bulk_insert {
        println!("  Insert {}: {:.0}ms ({:.0} ops/s)", r.label, r.duration_ms, r.ops_per_sec);
    }
    for r in &results.queries {
        println!("  Query {}: {:.1}ms ({:.0} ops/s)", r.label, r.duration_ms, r.ops_per_sec);
    }
    println!("  Concurrent API: {:.0} req/s ({} errors)", results.concurrent_api.requests_per_sec, results.concurrent_api.errors);
    for r in &results.crawl_throughput {
        println!("  Crawl @{}: {:.1} URLs/s", r.concurrency, r.urls_per_sec);
    }
    println!("  Schema filter: {:.1}% eliminated in {:.1}ms", results.schema_filtering.filter_rate_pct, results.schema_filtering.duration_ms);

    Ok(())
}

async fn bench_bulk_inserts(pool: &sqlx::PgPool) -> Result<Vec<BenchResult>> {
    let sizes = [1000, 5000, 10000, 15000];
    let mut results = Vec::new();
    let mut rng = rand::rng();

    for &size in &sizes {
        // Clean test data
        let _ = sqlx::query("DELETE FROM url_metadata WHERE domain LIKE 'stresstest%'")
            .execute(pool).await;

        let start = Instant::now();

        for i in 0..size {
            let url = format!("https://stresstest{}.com/page/{}", rng.random_range(1u32..500), i);
            let domain = format!("stresstest{}.com", i % 500);

            let _ = sqlx::query(
                "INSERT INTO url_metadata (url, domain, title, status_code) VALUES ($1, $2, $3, 200) ON CONFLICT (url) DO NOTHING"
            )
            .bind(&url)
            .bind(&domain)
            .bind(format!("Stress Test Page {}", i))
            .execute(pool)
            .await;
        }

        let elapsed = start.elapsed();
        let result = BenchResult {
            label: format!("{}K URLs", size / 1000),
            count: size,
            duration_ms: elapsed.as_secs_f64() * 1000.0,
            ops_per_sec: size as f64 / elapsed.as_secs_f64(),
        };
        println!("  {} URLs: {:.0}ms ({:.0} inserts/s)", size, result.duration_ms, result.ops_per_sec);
        results.push(result);
    }

    // Cleanup
    let _ = sqlx::query("DELETE FROM url_metadata WHERE domain LIKE 'stresstest%'")
        .execute(pool).await;

    Ok(results)
}

async fn bench_queries(pool: &sqlx::PgPool) -> Result<Vec<BenchResult>> {
    let mut results = Vec::new();

    // Paginated list
    let queries: Vec<(&str, &str)> = vec![
        ("List URLs (page 1, 50)", "SELECT * FROM url_metadata ORDER BY last_crawled_at DESC LIMIT 50 OFFSET 0"),
        ("List URLs (page 100, 50)", "SELECT * FROM url_metadata ORDER BY last_crawled_at DESC LIMIT 50 OFFSET 5000"),
        ("Filter by domain", "SELECT * FROM url_metadata WHERE domain = 'blog1.com' LIMIT 100"),
        ("Filter by schema (GIN)", "SELECT * FROM url_metadata WHERE schema_types @> ARRAY['Product'] LIMIT 100"),
        ("Count all URLs", "SELECT COUNT(*) FROM url_metadata"),
        ("Campaign join", "SELECT rc.*, c.name FROM relevancy_checks rc JOIN campaigns c ON c.id = rc.campaign_id ORDER BY rc.total_score DESC LIMIT 100"),
        ("Aggregate stats", "SELECT COUNT(*), AVG(total_score), MIN(total_score), MAX(total_score) FROM relevancy_checks"),
        ("Domain grouping", "SELECT domain, COUNT(*) FROM url_metadata GROUP BY domain ORDER BY COUNT(*) DESC LIMIT 20"),
    ];

    let iterations = 10;

    for (label, query) in &queries {
        let start = Instant::now();
        for _ in 0..iterations {
            let _ = sqlx::query(query).execute(pool).await;
        }
        let elapsed = start.elapsed();
        let avg_ms = (elapsed.as_secs_f64() * 1000.0) / iterations as f64;

        let result = BenchResult {
            label: label.to_string(),
            count: iterations,
            duration_ms: avg_ms,
            ops_per_sec: 1000.0 / avg_ms,
        };
        println!("  {}: {:.2}ms avg", label, avg_ms);
        results.push(result);
    }

    Ok(results)
}

async fn bench_concurrent_api(clients: usize, total_requests: usize) -> Result<ConcurrentResult> {
    let http = reqwest::Client::new();
    let requests_per_client = total_requests / clients;

    let start = Instant::now();
    let mut set = JoinSet::new();
    let errors = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

    for _ in 0..clients {
        let http = http.clone();
        let errors = errors.clone();

        set.spawn(async move {
            for _ in 0..requests_per_client {
                let endpoints = [
                    format!("{API_BASE}/health"),
                    format!("{API_BASE}/campaigns?page=1"),
                    format!("{API_BASE}/urls?page=1&per_page=10"),
                    format!("{API_BASE}/config"),
                    format!("{API_BASE}/stats/dashboard"),
                    format!("{API_BASE}/jobs"),
                ];

                let idx = rand::rng().random_range(0usize..endpoints.len());
                let endpoint = &endpoints[idx];

                match http.get(endpoint).send().await {
                    Ok(resp) if resp.status().is_success() => {}
                    _ => {
                        errors.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        });
    }

    while let Some(_) = set.join_next().await {}

    let elapsed = start.elapsed();
    let error_count = errors.load(std::sync::atomic::Ordering::Relaxed);

    let result = ConcurrentResult {
        concurrent_clients: clients,
        total_requests,
        duration_ms: elapsed.as_secs_f64() * 1000.0,
        requests_per_sec: total_requests as f64 / elapsed.as_secs_f64(),
        errors: error_count,
    };

    println!("  {} clients, {} requests: {:.0}ms ({:.0} req/s, {} errors)",
        clients, total_requests, result.duration_ms, result.requests_per_sec, error_count);

    Ok(result)
}

async fn bench_crawl_throughput() -> Result<Vec<CrawlResult>> {
    let mut results = Vec::new();
    let concurrency_levels = [10, 25, 50, 100];

    // Use httpbin.org/html as target (lightweight)
    let url_count = 50;

    for &concurrency in &concurrency_levels {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;

        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(concurrency));
        let start = Instant::now();
        let mut handles = Vec::new();

        for _ in 0..url_count {
            let permit = sem.clone().acquire_owned().await?;
            let client = client.clone();
            handles.push(tokio::spawn(async move {
                let _ = client.get("https://httpbin.org/html").send().await;
                drop(permit);
            }));
        }

        for h in handles {
            let _ = h.await;
        }

        let elapsed = start.elapsed();
        let result = CrawlResult {
            concurrency,
            urls_count: url_count,
            duration_ms: elapsed.as_secs_f64() * 1000.0,
            urls_per_sec: url_count as f64 / elapsed.as_secs_f64(),
        };

        println!("  Concurrency {}: {:.1} URLs/s ({:.0}ms for {} URLs)",
            concurrency, result.urls_per_sec, result.duration_ms, url_count);
        results.push(result);
    }

    Ok(results)
}

async fn bench_schema_filtering(pool: &sqlx::PgPool) -> Result<SchemaFilterResult> {
    let reject_schemas = vec![
        "Product".to_string(), "LocalBusiness".to_string(),
        "Organization".to_string(), "JobPosting".to_string(),
    ];

    let start = Instant::now();

    let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM url_metadata")
        .fetch_one(pool).await?;

    let filtered: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM url_metadata WHERE schema_types && $1"
    )
    .bind(&reject_schemas)
    .fetch_one(pool)
    .await?;

    let elapsed = start.elapsed();

    let total_count = total.0 as usize;
    let filtered_count = filtered.0 as usize;
    let passed_count = total_count - filtered_count;
    let filter_rate = if total_count > 0 {
        (filtered_count as f64 / total_count as f64) * 100.0
    } else {
        0.0
    };

    let result = SchemaFilterResult {
        total_urls: total_count,
        filtered_count,
        passed_count,
        filter_rate_pct: (filter_rate * 10.0).round() / 10.0,
        duration_ms: elapsed.as_secs_f64() * 1000.0,
    };

    println!("  {} total, {} filtered ({:.1}%), {} passed in {:.1}ms",
        total_count, filtered_count, filter_rate, passed_count, result.duration_ms);

    Ok(result)
}
