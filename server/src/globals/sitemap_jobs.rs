// Reading sites' sitemaps (globals/sitemaps.rs), shared out between Lighthouse nodes the way Traffic Light shares jobs
// out between runners, so that with several nodes each site's sitemaps are read by one of them rather than all of
// them at once. Each site is a job, a row in the sitemap_jobs table:
//
//   pending -> running -> completed (due again after [crawl] sitemap_refresh_hours)
//                      -> failed    (e.g. robots.txt couldn't be fetched; due again after RETRY_MS)
//
// - A site is scheduled (`pending`, due now) when one of its pages is handed to a crawler with no depth limit
//   (globals/crawl_queue.rs), by `lighthouse crawl <url>`, and when a node starts, for each site OpenSearch already
//   knows the sitemaps of (globals/sites.rs). Scheduling a site that already has a job leaves it as it is.
// - Each node runs [crawl] sitemap_capacity workers (default 2), so it reads at most that many sites' sitemaps at
//   once. A worker claims the job that's been due longest in a transaction with its row locked, so two nodes never
//   claim the same one; a node that finds a row locked skips to the next instead of waiting.
// - A node is its name (LIGHTHOUSE_NODE, otherwise HOSTNAME) and a nonce it makes up when it starts. A node that
//   restarts can't still be running jobs from before, so it hands back `running` ones with its name and an old nonce.
//   One that dies without coming back has its jobs handed out again when their lease runs out.

use std::time::{Duration, Instant};

use diesel::prelude::*;
use diesel::MysqlConnection;
use once_cell::sync::Lazy;

use crate::global::{generate_random_id, now_ms};
use crate::tables::sitemap_jobs;
use crate::CONFIG_VALUE;

const DEFAULT_CAPACITY: usize = 2;
// How long a node has to finish a job before another may take it over.
const LEASE_MS: i64 = 30 * 60 * 1000;
// A failed job is tried again after this.
const RETRY_MS: i64 = 60 * 60 * 1000;
// How long a worker with nothing to do waits before looking again.
const IDLE: Duration = Duration::from_secs(60);

// This node: (name, nonce).
static NODE: Lazy<(String, String)> = Lazy::new(|| {
    let name = std::env::var("LIGHTHOUSE_NODE").or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "lighthouse".to_string());
    (name, generate_random_id())
});

/// Schedules a read of the site's sitemaps, unless it already has a job. `origin` is like "https://example.com".
pub fn schedule(db: &mut MysqlConnection, origin: &str) -> QueryResult<()> {
    diesel::insert_or_ignore_into(sitemap_jobs::table)
        .values((
            sitemap_jobs::origin.eq(origin),
            sitemap_jobs::status.eq("pending"),
            sitemap_jobs::due.eq(now_ms()),
        ))
        .execute(db)?;
    Ok(())
}

/// Background task: hands back this node's jobs from before it restarted, schedules the sites OpenSearch knows, then
/// runs the workers. Runs for the lifetime of the server.
pub async fn run() {
    let (name, nonce) = &*NODE;
    log::info!("sitemap jobs: running as node {name} ({nonce})");
    match crate::DB_POOL.get() {
        Ok(mut db) => match release_previous(&mut db) {
            Ok(0) => {}
            Ok(n) => log::info!("sitemap jobs: handed back {n} job(s) node {name} was running before it restarted"),
            Err(e) => log::warn!("sitemap jobs: couldn't hand back jobs from before a restart: {e}"),
        },
        Err(e) => log::warn!("sitemap jobs: {e}"),
    }
    if let Err(e) = schedule_known_sites().await {
        log::warn!("sitemap jobs: couldn't schedule known sites: {e}");
    }

    let capacity = CONFIG_VALUE.crawl.as_ref().and_then(|crawl| crawl.sitemap_capacity).unwrap_or(DEFAULT_CAPACITY);
    for _ in 0..capacity {
        tokio::spawn(work());
    }
}

// The `running` jobs this node (by name) left behind when it restarted, back to `pending`.
fn release_previous(db: &mut MysqlConnection) -> QueryResult<usize> {
    let (name, nonce) = &*NODE;
    diesel::update(sitemap_jobs::table
        .filter(sitemap_jobs::status.eq("running"))
        .filter(sitemap_jobs::node.eq(name))
        .filter(sitemap_jobs::nonce.ne(nonce)))
    .set((
        sitemap_jobs::status.eq("pending"),
        sitemap_jobs::node.eq(None::<String>),
        sitemap_jobs::nonce.eq(None::<String>),
        sitemap_jobs::lease_until.eq(None::<i64>),
    ))
    .execute(db)
}

// Sites whose sitemaps have been read before (they have jobs once one of their pages is next crawled, but this also
// covers ones with nothing queued, which are still due re-reads).
async fn schedule_known_sites() -> Result<(), String> {
    let origins = crate::globals::sites::sitemaps_due(i64::MAX, 10_000).await?;
    let mut db = crate::DB_POOL.get().map_err(|e| e.to_string())?;
    for origin in origins {
        schedule(&mut db, &origin).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// One worker: claims a due job, runs it, and looks for the next.
async fn work() {
    loop {
        match next_job().await {
            Ok(true) => {}
            Ok(false) => tokio::time::sleep(IDLE).await,
            Err(e) => {
                log::warn!("sitemap jobs: {e}");
                tokio::time::sleep(IDLE).await;
            }
        }
    }
}

// Runs the next due job, if there is one (and says whether there was).
async fn next_job() -> Result<bool, String> {
    // The connection isn't held while the sitemaps are read.
    let claimed = claim(&mut *crate::DB_POOL.get().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let Some(origin) = claimed else { return Ok(false) };

    log::info!("sitemap jobs: reading {origin}'s sitemaps");
    let started = Instant::now();
    let result = crate::globals::sitemaps::refresh_if_due(&origin).await;
    match &result {
        Ok((queued, _)) => log::info!("sitemap jobs: {origin}: queued {queued} URL(s) in {:.0?}", started.elapsed()),
        Err(e) => log::warn!("sitemap jobs: {origin}: {e}"),
    }

    let mut db = crate::DB_POOL.get().map_err(|e| e.to_string())?;
    if !finish(&mut db, &origin, result).map_err(|e| e.to_string())? {
        log::warn!("sitemap jobs: {origin} was taken over by another node before this one finished (its lease ran out)");
    }
    Ok(true)
}

// Claims the job that's been due longest (or a `running` one whose lease has run out) for this node. A job another
// node is claiming at the same moment is locked, and skipped rather than waited for (SKIP LOCKED, MySQL 8.0.1+ /
// MariaDB 10.6+).
fn claim(db: &mut MysqlConnection) -> QueryResult<Option<String>> {
    let (name, nonce) = &*NODE;
    db.transaction(|conn| {
        let now = now_ms();
        let next: Option<String> = sitemap_jobs::table
            .filter(
                sitemap_jobs::status.ne("running").and(sitemap_jobs::due.le(now))
                    .or(sitemap_jobs::status.eq("running").and(sitemap_jobs::lease_until.lt(now)))
            )
            .order(sitemap_jobs::due.asc())
            .select(sitemap_jobs::origin)
            .for_update()
            .skip_locked()
            .first(conn)
            .optional()?;
        let Some(origin) = next else { return Ok(None) };

        diesel::update(sitemap_jobs::table.find(&origin))
            .set((
                sitemap_jobs::status.eq("running"),
                sitemap_jobs::node.eq(name),
                sitemap_jobs::nonce.eq(nonce),
                sitemap_jobs::started.eq(now),
                sitemap_jobs::lease_until.eq(now + LEASE_MS),
            ))
            .execute(conn)?;
        Ok(Some(origin))
    })
}

// Records how the job went, if it's still this node's. Returns whether it was.
fn finish(db: &mut MysqlConnection, origin: &str, result: Result<(usize, i64), String>) -> QueryResult<bool> {
    let (name, nonce) = &*NODE;
    let now = now_ms();
    let ours = sitemap_jobs::table
        .filter(sitemap_jobs::origin.eq(origin))
        .filter(sitemap_jobs::status.eq("running"))
        .filter(sitemap_jobs::node.eq(name))
        .filter(sitemap_jobs::nonce.eq(nonce));
    let (status, due, queued, error) = match result {
        Ok((queued, due)) => ("completed", due, Some(queued as i64), None),
        Err(e) => ("failed", now + RETRY_MS, None, Some(e)),
    };
    let updated = diesel::update(ours)
        .set((
            sitemap_jobs::status.eq(status),
            sitemap_jobs::due.eq(due),
            sitemap_jobs::finished.eq(now),
            sitemap_jobs::lease_until.eq(None::<i64>),
            sitemap_jobs::queued.eq(queued),
            sitemap_jobs::error.eq(error),
        ))
        .execute(db)?;
    Ok(updated == 1)
}
