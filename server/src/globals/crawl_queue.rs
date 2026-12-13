// The crawl queue. A URL's status goes:
//
//   pending -> crawling -> crawled
//
// URLs are added as `pending` when a crawled page links to them (endpoints/native_api/crawler.rs) or a sitemap lists
// them (globals/sitemaps.rs). Whether its site's robots.txt (globals/robots.rs) allows crawling one is checked when
// it's handed to a crawler (claim_next_url), so it's decided by robots.txt as it is then, however long the URL waited:
// one robots.txt disallows is marked `disallowed` and skipped. `lighthouse crawl <url>` also checks robots.txt itself
// before queueing, to say so straight away. Anything outside [crawl] allowed_domains is never added, and one that's
// already queued when the allowlist changes is marked `blocked` instead of being handed to a crawler.
//
// `considering` is from before that: URLs used to wait in it for consider_queue (commented out below) to check
// robots.txt in the background. Any still in it are handed out like `pending` ones.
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

// How many queued URLs one request for work looks at before giving up, e.g. past a run that robots.txt disallows.
const MAX_CLAIM_TRIES: usize = 200;

/// Claims the oldest queued URL that may be crawled for `node_id`, moving it `pending` -> `crawling`, and returns it
/// (None when there isn't one). Each URL is claimed first and then checked: one outside [crawl] allowed_domains is
/// marked `blocked` and one its site's robots.txt disallows `disallowed`, and the next is claimed; one whose robots.txt
/// can't be fetched right now goes back to `pending` for a later request. A URL handed out with no depth limit also
/// schedules a read of its site's sitemaps (globals/sitemap_jobs.rs).
pub async fn claim_next_url(db: &mut MysqlConnection, node_id: &str) -> QueryResult<Option<CrawlerQueue>> {
    // Ones whose robots.txt couldn't be fetched, put back for a later request.
    let mut skipped: Vec<i64> = Vec::new();
    for _ in 0..MAX_CLAIM_TRIES {
        let Some(item) = claim(db, node_id, &skipped)? else { return Ok(None) };
        let url = item.url.clone().unwrap_or_default();
        let ours = crawler_queue::table
            .filter(crawler_queue::id.eq(item.id))
            .filter(crawler_queue::status.eq("crawling"))
            .filter(crawler_queue::crawling_node.eq(node_id));

        let refused = if !crawl_allowed(&url) {
            "blocked"
        } else {
            match crate::globals::robots::check(&url).await {
                crate::globals::robots::Verdict::Allowed => {
                    // Depth-limited crawls don't pull in the rest of the site.
                    if item.depth.is_none() {
                        if let Ok(parsed) = Url::parse(&url) {
                            if let Err(e) = crate::globals::sitemap_jobs::schedule(db, &parsed.origin().ascii_serialization()) {
                                log::warn!("claim_next_url: couldn't schedule {url}'s sitemaps: {e}");
                            }
                        }
                    }
                    return Ok(Some(item));
                }
                crate::globals::robots::Verdict::Disallowed(reason) => {
                    log::debug!("claim_next_url: not crawling {url}: {reason}");
                    "disallowed"
                }
                crate::globals::robots::Verdict::Unreachable(reason) => {
                    log::debug!("claim_next_url: {url} waits: {reason}");
                    skipped.push(item.id);
                    "pending"
                }
            }
        };
        diesel::update(ours)
            .set((
                crawler_queue::status.eq(refused),
                crawler_queue::crawling_node.eq(None::<String>),
                crawler_queue::crawling_since.eq(None::<i64>),
            ))
            .execute(db)?;
    }
    Ok(None)
}

// Claims the oldest queued URL (other than `skipped`) for `node_id`, as `crawling`. Rows another crawler is claiming at
// the same moment are locked, and skipped rather than waited for (SKIP LOCKED, MySQL 8.0.1+ / MariaDB 10.6+), so
// concurrent claims each get a different URL straight away.
fn claim(db: &mut MysqlConnection, node_id: &str, skipped: &[i64]) -> QueryResult<Option<CrawlerQueue>> {
    db.transaction(|conn| {
        let next: Option<CrawlerQueue> = crawler_queue::table
            .filter(crawler_queue::status.eq_any(["pending", "considering"]))
            .filter(crawler_queue::id.ne_all(skipped))
            .order(crawler_queue::created.asc())
            .for_update()
            .skip_locked()
            .first::<CrawlerQueue>(conn)
            .optional()?;
        let Some(item) = next else { return Ok(None) };

        diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)))
            .set((
                crawler_queue::status.eq("crawling"),
                crawler_queue::crawling_node.eq(node_id),
                crawler_queue::crawling_since.eq(get_timestamp() as i64),
            ))
            .execute(conn)?;
        Ok(Some(item))
    })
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
