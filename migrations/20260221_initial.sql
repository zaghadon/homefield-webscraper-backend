-- Initial schema for Web Relevancy Scoring System

CREATE TABLE IF NOT EXISTS url_metadata (
    id SERIAL PRIMARY KEY,
    url VARCHAR(2048) UNIQUE NOT NULL,
    domain VARCHAR(255),
    title TEXT,
    meta_description TEXT,
    h1 TEXT,
    h2s TEXT[],
    body_snippet TEXT,
    schema_types TEXT[],
    status_code INT,
    canonical_url VARCHAR(2048),
    first_crawled_at TIMESTAMPTZ DEFAULT NOW(),
    last_crawled_at TIMESTAMPTZ DEFAULT NOW(),
    crawl_count INT DEFAULT 1
);

CREATE INDEX IF NOT EXISTS idx_url_metadata_domain ON url_metadata(domain);
CREATE INDEX IF NOT EXISTS idx_url_metadata_status_code ON url_metadata(status_code);
CREATE INDEX IF NOT EXISTS idx_url_metadata_schema_types ON url_metadata USING GIN(schema_types);
CREATE INDEX IF NOT EXISTS idx_url_metadata_last_crawled ON url_metadata(last_crawled_at);

CREATE TABLE IF NOT EXISTS system_config (
    id SERIAL PRIMARY KEY,
    config_key VARCHAR(255) UNIQUE NOT NULL,
    config_value JSONB NOT NULL,
    description TEXT,
    updated_at TIMESTAMPTZ DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS campaigns (
    id SERIAL PRIMARY KEY,
    name VARCHAR(255) NOT NULL,
    reference_url VARCHAR(2048),
    status VARCHAR(50) DEFAULT 'pending',
    created_at TIMESTAMPTZ DEFAULT NOW(),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    duration_seconds INT,
    urls_processed INT DEFAULT 0,
    urls_approved INT DEFAULT 0,
    urls_rejected INT DEFAULT 0,
    claude_api_calls INT DEFAULT 0,
    tokens_used INT DEFAULT 0,
    estimated_cost_usd DOUBLE PRECISION DEFAULT 0
);

CREATE TABLE IF NOT EXISTS relevancy_checks (
    id SERIAL PRIMARY KEY,
    campaign_id INT REFERENCES campaigns(id) ON DELETE CASCADE,
    target_url VARCHAR(2048) NOT NULL,
    total_score INT,
    relevancy_score INT,
    quality_score INT,
    authority_score INT,
    reasoning TEXT,
    checked_at TIMESTAMPTZ DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_relevancy_campaign ON relevancy_checks(campaign_id);
CREATE INDEX IF NOT EXISTS idx_relevancy_score ON relevancy_checks(total_score);

CREATE TABLE IF NOT EXISTS jobs (
    id UUID PRIMARY KEY,
    job_type VARCHAR(100) NOT NULL,
    campaign_id INT REFERENCES campaigns(id) ON DELETE SET NULL,
    payload JSONB DEFAULT '{}',
    status VARCHAR(50) DEFAULT 'pending',
    priority INT DEFAULT 5,
    created_at TIMESTAMPTZ DEFAULT NOW(),
    started_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    error TEXT,
    retry_count INT DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_jobs_status ON jobs(status);
CREATE INDEX IF NOT EXISTS idx_jobs_type ON jobs(job_type);
CREATE INDEX IF NOT EXISTS idx_jobs_campaign ON jobs(campaign_id);

-- Seed default config
INSERT INTO system_config (config_key, config_value, description) VALUES
    ('scoring_weights', '{"relevancy": 40, "quality": 30, "authority": 30}', 'Point weights for each scoring dimension'),
    ('schema_auto_reject', '["Product", "LocalBusiness", "Organization", "JobPosting"]', 'Schema types to auto-reject before AI scoring'),
    ('decision_thresholds', '{"approve": 75, "reject": 65}', 'Score thresholds for auto-approve/reject'),
    ('ai_model', '"claude-sonnet-4-20250514"', 'Claude model to use for scoring'),
    ('ai_batch_size', '20', 'Number of URLs per AI API call'),
    ('crawl_concurrency', '50', 'Max concurrent crawl requests'),
    ('crawl_timeout_secs', '10', 'Timeout per crawl request in seconds'),
    ('stale_threshold_days', '30', 'Days before cached URL data is considered stale')
ON CONFLICT (config_key) DO NOTHING;
