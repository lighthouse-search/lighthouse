// The crawl queue. A URL's status goes:
//
//   considering -> pending -> crawling -> crawled
//
// URLs are added as `considering` when a crawled page links to them (endpoints/native_api/crawler.rs), and
// consider_queue checks them against their site's robots.txt (globals/robots.rs) before they become `pending`;
// `lighthouse crawl <url>` checks robots.txt itself and adds them as `pending`. Ones robots.txt disallows are marked
// `disallowed`. Anything outside [crawl] allowed_domains is never added, and one that's already queued when the
// allowlist changes is marked `blocked` instead of being handed to a crawler.
//
// A URL's `depth` is how many more links to follow from it (`lighthouse crawl --depth`): links found on it are queued
// with one less, and none are queued from a page at 0. NULL is no limit, which links from it inherit. Depth-limited
// URLs don't get their sites' sitemaps read, which would queue the whole site.
//
// `lighthouse crawl remove` deletes URLs from the queue (cli/crawl.rs).

use diesel::prelude::*;
use diesel::MysqlConnection;
use url::Url;

use crate::global::get_timestamp;
use crate::structs::CrawlerQueue;
use crate::tables::crawler_queue;
use crate::CONFIG_VALUE;

/// Whether `url` may be crawled: an http(s) URL without credentials, on a site [crawl] allowed_domains allows.
pub fn crawl_allowed(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    if (url.scheme() != "http" && url.scheme() != "https") || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let allowed = CONFIG_VALUE.crawl.as_ref().and_then(|crawl| crawl.allowed_domains.as_deref());
    url.host_str().map(|host| domain_allowed(host, allowed)).unwrap_or(false)
}

/// Whether `host` is one of the `allowed` domains or a subdomain of one. No list allows everything.
pub fn domain_allowed(host: &str, allowed: Option<&[String]>) -> bool {
    let Some(allowed) = allowed else { return true };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    allowed.iter().any(|domain| {
        // Lenient about how domains are written: "Example.com", ".example.com", "*.example.com" and "example.com."
        // all mean example.com and its subdomains.
        let domain = domain.trim().trim_start_matches("*.").trim_matches('.').to_ascii_lowercase();
        !domain.is_empty() && (host == domain || host.ends_with(&format!(".{domain}")))
    })
}

/// Every status a queued URL can have.
pub const STATUSES: [&str; 7] = ["considering", "pending", "crawling", "crawled", "blocked", "disallowed", "failed"];

pub enum Enqueued {
    Added,
    // It had been crawled (or blocked, or failed) before, and is queued again.
    Requeued,
    // It's already waiting or being crawled, with this status. Its depth is changed to the one given.
    AlreadyQueued(String),
}

/// Queues `url` to be crawled next (as `pending`, skipping consideration), or again if it's been crawled before,
/// following `depth` links from it (None: no limit). The caller checks `crawl_allowed` first.
pub fn enqueue(db: &mut MysqlConnection, url: &str, depth: Option<i32>) -> QueryResult<Enqueued> {
    db.transaction(|conn| {
        let existing: Option<CrawlerQueue> = crawler_queue::table
            .filter(crawler_queue::url.eq(url))
            .for_update()
            .first::<CrawlerQueue>(conn)
            .optional()?;

        match existing {
            Some(item) => match item.status.as_deref() {
                Some(status @ ("considering" | "pending" | "crawling")) => {
                    // A page being crawled reads its depth when it's indexed, so this still applies to it.
                    diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)))
                        .set(crawler_queue::depth.eq(depth))
                        .execute(conn)?;
                    Ok(Enqueued::AlreadyQueued(status.to_string()))
                }
                _ => {
                    diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)))
                        .set((
                            crawler_queue::status.eq("pending"),
                            crawler_queue::crawling_node.eq(None::<String>),
                            crawler_queue::crawling_since.eq(None::<i64>),
                            crawler_queue::depth.eq(depth),
                        ))
                        .execute(conn)?;
                    Ok(Enqueued::Requeued)
                }
            },
            None => {
                diesel::insert_into(crawler_queue::table)
                    .values((
                        crawler_queue::url.eq(url),
                        crawler_queue::status.eq("pending"),
                        crawler_queue::created.eq(get_timestamp() as i64),
                        crawler_queue::depth.eq(depth),
                    ))
                    .execute(conn)?;
                Ok(Enqueued::Added)
            }
        }
    })
}

/// Reads the oldest `pending` URL from SQL and atomically claims it for
/// `node_id`, transitioning it `pending` -> `crawling`. The select + update run
/// inside a transaction with a row lock (`FOR UPDATE`) so two crawl nodes can
/// never claim the same URL. URLs [crawl] allowed_domains no longer allows are
/// marked `blocked` and skipped. Returns `None` when the queue is empty.
pub fn claim_next_url(db: &mut MysqlConnection, node_id: &str) -> Option<CrawlerQueue> {
    db.transaction::<_, diesel::result::Error, _>(|conn| {
        let item = loop {
            let next: Option<CrawlerQueue> = crawler_queue::table
                .filter(crawler_queue::status.eq("pending"))
                .order(crawler_queue::created.asc())
                .for_update()
                .first::<CrawlerQueue>(conn)
                .optional()?;

            let Some(item) = next else {
                return Ok(None);
            };
            if crawl_allowed(item.url.as_deref().unwrap_or_default()) {
                break item;
            }
            diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)))
                .set(crawler_queue::status.eq("blocked"))
                .execute(conn)?;
        };

        diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)))
            .set((
                crawler_queue::status.eq("crawling"),
                crawler_queue::crawling_node.eq(node_id),
                crawler_queue::crawling_since.eq(get_timestamp() as i64),
            ))
            .execute(conn)?;

        Ok(Some(item))
    })
    .expect("Failed to claim URL from crawl queue")
}

// How many `considering` URLs consider_queue loads at once.
const CONSIDER_BATCH: i64 = 200;

/// Background task: decides what happens to each `considering` URL. One its site's robots.txt allows becomes
/// `pending`, so the crawl queue API hands it out; one it disallows (or whose Content-Signal doesn't allow search)
/// becomes `disallowed`; one outside [crawl] allowed_domains becomes `blocked`. If robots.txt can't be fetched right
/// now, the URL stays `considering` and is tried again next pass. Runs for the lifetime of the server.
pub async fn consider_queue() {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        if let Err(e) = consider_pass().await {
            log::error!("consider_queue: {e}");
        }
        // Sites already known whose sitemaps are due a re-read (globals/sitemaps.rs).
        match crate::globals::sitemaps::refresh_overdue().await {
            Ok(n) if n > 0 => log::info!("consider_queue: queued {n} URL(s) from sitemaps"),
            Ok(_) => {}
            Err(e) => log::warn!("consider_queue: sitemaps: {e}"),
        }
    }
}

// One pass over every `considering` URL, in batches by id.
async fn consider_pass() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut after_id: i64 = 0;
    let (mut promoted, mut disallowed, mut waiting, mut from_sitemaps) = (0, 0, 0, 0);
    // Sites seen this pass, whose sitemaps are read if they're new or due (globals/sitemaps.rs).
    let mut sites: std::collections::HashSet<String> = std::collections::HashSet::new();
    loop {
        let batch: Vec<CrawlerQueue> = crawler_queue::table
            .filter(crawler_queue::status.eq("considering"))
            .filter(crawler_queue::id.gt(after_id))
            .order(crawler_queue::id.asc())
            .limit(CONSIDER_BATCH)
            .load(&mut *crate::DB_POOL.get()?)?;
        let Some(last) = batch.last() else { break };
        after_id = last.id;

        for item in &batch {
            let url = item.url.as_deref().unwrap_or_default();
            // Depth-limited crawls don't pull in the rest of the site.
            if let (true, None, Ok(parsed)) = (crawl_allowed(url), item.depth, Url::parse(url)) {
                let origin = parsed.origin().ascii_serialization();
                if sites.insert(origin.clone()) {
                    match crate::globals::sitemaps::refresh_if_due(&origin).await {
                        Ok(n) => from_sitemaps += n,
                        Err(e) => log::warn!("consider_queue: sitemaps for {origin}: {e}"),
                    }
                }
            }
            let status = if !crawl_allowed(url) {
                "blocked"
            } else {
                match crate::globals::robots::check(url).await {
                    crate::globals::robots::Verdict::Allowed => {
                        promoted += 1;
                        "pending"
                    }
                    crate::globals::robots::Verdict::Disallowed(reason) => {
                        log::debug!("consider_queue: not crawling {url}: {reason}");
                        disallowed += 1;
                        "disallowed"
                    }
                    crate::globals::robots::Verdict::Unreachable(reason) => {
                        log::debug!("consider_queue: {url} waits: {reason}");
                        waiting += 1;
                        continue;
                    }
                }
            };
            diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)).filter(crawler_queue::status.eq("considering")))
                .set(crawler_queue::status.eq(status))
                .execute(&mut *crate::DB_POOL.get()?)?;
        }
    }
    if promoted + disallowed + waiting + from_sitemaps > 0 {
        log::info!("consider_queue: {promoted} URL(s) to crawl, {disallowed} disallowed by robots.txt, {waiting} waiting for robots.txt, {from_sitemaps} queued from sitemaps");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_covers_domains_and_their_subdomains() {
        let allowed = vec!["Example.com".to_string(), "*.wikipedia.org".to_string()];
        let allowed = Some(allowed.as_slice());
        assert!(domain_allowed("example.com", allowed));
        assert!(domain_allowed("www.EXAMPLE.com.", allowed));
        assert!(domain_allowed("en.wikipedia.org", allowed));
        assert!(domain_allowed("wikipedia.org", allowed));
        assert!(!domain_allowed("notexample.com", allowed));
        assert!(!domain_allowed("example.com.evil.net", allowed));
        assert!(!domain_allowed("anything.net", Some(&[])));
        assert!(domain_allowed("anything.net", None));
    }
}
