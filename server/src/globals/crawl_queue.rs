// The crawl queue. A URL's status goes:
//
//   considering -> pending -> crawling -> crawled
//
// URLs are added as `considering` when a crawled page links to them (endpoints/native_api/crawler.rs), or as
// `pending` by `lighthouse crawl <url>`. Anything outside [crawl] allowed_domains is never added, and one that's
// already queued when the allowlist changes is marked `blocked` instead of being handed to a crawler.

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

pub enum Enqueued {
    Added,
    // It had been crawled (or blocked, or failed) before, and is queued again.
    Requeued,
    // It's already waiting or being crawled, with this status.
    AlreadyQueued(String),
}

/// Queues `url` to be crawled next (as `pending`, skipping consideration), or again if it's been crawled before.
/// The caller checks `crawl_allowed` first.
pub fn enqueue(db: &mut MysqlConnection, url: &str) -> QueryResult<Enqueued> {
    db.transaction(|conn| {
        let existing: Option<CrawlerQueue> = crawler_queue::table
            .filter(crawler_queue::url.eq(url))
            .for_update()
            .first::<CrawlerQueue>(conn)
            .optional()?;

        match existing {
            Some(item) => match item.status.as_deref() {
                Some(status @ ("considering" | "pending" | "crawling")) => Ok(Enqueued::AlreadyQueued(status.to_string())),
                _ => {
                    diesel::update(crawler_queue::table.filter(crawler_queue::id.eq(item.id)))
                        .set((
                            crawler_queue::status.eq("pending"),
                            crawler_queue::crawling_node.eq(None::<String>),
                            crawler_queue::crawling_since.eq(None::<i64>),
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

/// Background worker: promotes URLs that have cleared consideration
/// (`considering` -> `pending`) so the crawl queue API has something to hand
/// out. Runs on its own thread for the lifetime of the process.
pub fn consider_queue() {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));

        let mut db = match crate::DB_POOL.get() {
            Ok(db) => db,
            Err(e) => {
                log::error!("consider_queue: failed to get DB connection: {e}");
                continue;
            }
        };

        // TODO: real consideration (robots.txt, per-host rate limits, dedup
        // against already-indexed URLs). For now every considered URL is
        // promoted straight to pending.
        let result = diesel::update(
            crawler_queue::table.filter(crawler_queue::status.eq("considering")),
        )
        .set(crawler_queue::status.eq("pending"))
        .execute(&mut *db);

        match result {
            Ok(n) if n > 0 => log::info!("consider_queue: promoted {n} URL(s) to pending"),
            Ok(_) => {}
            Err(e) => log::error!("consider_queue: promotion failed: {e}"),
        }
    }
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
