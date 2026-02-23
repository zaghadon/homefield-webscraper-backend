# Experiments: Stress Test & Performance Benchmarking

Benchmarking suite for the Relevance Engine. Seeds 15K realistic URLs, runs performance benchmarks across all system components, and generates data visualizations.

## Prerequisites

- Running PostgreSQL with the `relevance_engine` database seeded
- Running backend server on port 3001 (for API benchmarks)
- Python 3.10+ with matplotlib (for visualization)

## Step 1: Seed Data

Populates the database with 15,000 URLs across 500 domains, 5 campaigns of varying sizes, and scored relevancy checks.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo run --bin seed-data
```

**Output:**
- 15K URLs with realistic metadata and schema type distribution
- 5 campaigns (100, 500, 1K, 5K, 8.4K URLs)
- Relevancy checks with randomized scores
- Schema distribution summary

## Step 2: Run Stress Test

Ensure the backend is running (`cargo run --bin relevance-engine`), then:

```bash
cargo run --bin stress-test --release
```

**Benchmarks performed:**

| Phase | What | Measures |
|---|---|---|
| 1. Bulk Insert | Insert 1K, 5K, 10K, 15K URLs | Insert throughput (ops/s) |
| 2. Query | Paginated list, domain filter, schema filter (GIN), aggregations, joins | Query latency (ms) |
| 3. Concurrent API | 50 clients, 500 total requests across all endpoints | Requests/second, error rate |
| 4. Crawl Throughput | Fetch URLs at concurrency 10, 25, 50, 100 | URLs/second |
| 5. Schema Filter | Filter 15K URLs by reject schema types | Filter rate (%), speed |

Results are written to `experiments/results.json`.

## Step 3: Visualize

```bash
pip install matplotlib
python experiments/visualize.py
```

**Charts generated in `experiments/charts/`:**

| Chart | Description |
|---|---|
| `bulk_insert.png` | Bar chart: insert time vs batch size with ops/s labels |
| `query_latency.png` | Horizontal bars: query response times with threshold lines |
| `crawl_throughput.png` | Line chart: URLs/second vs concurrency level |
| `schema_filtering.png` | Pie chart + before/after bar: schema filter effectiveness |
| `summary_table.png` | Full summary table with all benchmarks |

## Interpreting Results

**Spec targets:**
- 10K URLs processed in <1 hour → need 2.8+ URLs/sec sustained
- Database queries <5 seconds for 10K URL retrieval
- Schema filtering eliminates 35-45% before AI scoring
- <1% error rate

**What to look for:**
- Bulk insert: should handle 15K in under 60 seconds
- Query latency: all queries should be <100ms with proper indexes
- Concurrent API: should sustain 100+ req/s with <1% errors
- Crawl throughput: concurrency 50+ should exceed 10 URLs/s (network-dependent)
- Schema filtering: should hit 35-45% elimination rate with seed data distribution
