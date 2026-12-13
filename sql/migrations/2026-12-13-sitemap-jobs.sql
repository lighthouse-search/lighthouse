-- Adds sitemap_jobs: sites whose sitemaps are read, as jobs one Lighthouse node at a time takes on
-- (server/src/globals/sitemap_jobs.rs). New databases get this from create_tables.sql.
-- Each node schedules the sites OpenSearch already knows when it starts, so nothing needs copying in.
USE lighthouse;

CREATE TABLE IF NOT EXISTS sitemap_jobs (
    origin VARCHAR(255) PRIMARY KEY,
    -- pending, running, completed, failed
    status VARCHAR(32) NOT NULL,
    -- When it's next to be read, ms since the epoch.
    due BIGINT NOT NULL,
    -- The node running it (or that last did): its name, and the nonce it made up when it started.
    node VARCHAR(255) NULL,
    nonce VARCHAR(64) NULL,
    started BIGINT NULL,
    -- When another node may take it over, if this one hasn't finished.
    lease_until BIGINT NULL,
    finished BIGINT NULL,
    -- How many URLs the last read queued, or why it failed.
    queued BIGINT NULL,
    error TEXT NULL,
    INDEX (status, due)
);
