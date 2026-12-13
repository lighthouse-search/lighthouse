// Sitemaps (https://www.sitemaps.org/protocol.html), read to find a site's pages.
//
// A site's sitemaps are read when it first has a page crawled, and again every [crawl] sitemap_refresh_hours (default
// a week), as jobs that one Lighthouse node at a time takes on (globals/sitemap_jobs.rs). The pages they list are
// queued as `pending`, and get the same allowlist and robots.txt checks as any other URL when they're handed to a
// crawler. Sitemaps are found from robots.txt's Sitemap lines,
// otherwise /sitemap.xml. A sitemap index's sitemaps are read too, gzipped ones are unpacked, and only pages on the
// site itself are taken (as the protocol requires). When they were last read is kept in OpenSearch
// (globals/sites.rs).

use std::collections::{HashSet, VecDeque};
use std::io::Read;

use diesel::prelude::*;
use serde_json::json;
use url::Url;

use crate::global::now_ms;
use crate::globals::crawl_queue::crawl_allowed;
use crate::globals::robots::{self, Fetched, Verdict};
use crate::tables::crawler_queue;

const DEFAULT_REFRESH_HOURS: u64 = 7 * 24;
// Limits per site per read. The protocol allows 50,000 URLs and 50 MB (uncompressed) per sitemap.
const MAX_SITEMAPS: usize = 50;
const MAX_URLS: usize = 50_000;
const MAX_SITEMAP_BYTES: usize = 50 * 1024 * 1024;

fn refresh_after_ms() -> i64 {
    let hours = crate::CONFIG_VALUE.crawl.as_ref().and_then(|crawl| crawl.sitemap_refresh_hours).unwrap_or(DEFAULT_REFRESH_HOURS);
    (hours * 60 * 60 * 1000) as i64
}

/// When a site's sitemaps were read last, they're next due a read sitemap_refresh_hours after.
pub fn next_due(read_ms: i64) -> i64 {
    read_ms + refresh_after_ms()
}

/// Reads the site's sitemaps and queues their pages, if they haven't been read within sitemap_refresh_hours.
/// Returns how many URLs were queued, and when they're next due a read (ms since the epoch). `origin` is like
/// "https://example.com".
pub async fn refresh_if_due(origin: &str) -> Result<(usize, i64), String> {
    if !crawl_allowed(&format!("{origin}/")) {
        return Ok((0, next_due(now_ms())));
    }
    let site = crate::globals::sites::get(origin).await?;
    let checked = site.as_ref().and_then(|site| site["sitemaps_checked"].as_i64());
    if let Some(checked) = checked.filter(|checked| now_ms() - checked < refresh_after_ms()) {
        return Ok((0, next_due(checked)));
    }

    let robots = robots::robots_for(origin).await;
    let listed = match &*robots {
        Fetched::Rules(rules) => rules.sitemaps.clone(),
        Fetched::Unrestricted => Vec::new(),
        // Tried again later (sitemap_jobs.rs retries failed jobs).
        Fetched::Unreachable(reason) => return Err(reason.clone()),
    };
    let start = if listed.is_empty() { vec![format!("{origin}/sitemap.xml")] } else { listed };

    let mut queue: VecDeque<String> = start.into();
    let mut seen_sitemaps: HashSet<String> = HashSet::new();
    let mut pages: Vec<(String, String)> = Vec::new();
    let mut seen_pages: HashSet<String> = HashSet::new();
    while let Some(sitemap) = queue.pop_front() {
        if seen_sitemaps.len() >= MAX_SITEMAPS || pages.len() >= MAX_URLS {
            break;
        }
        if !seen_sitemaps.insert(sitemap.clone()) {
            continue;
        }
        // A sitemap on the site itself is fetched only if robots.txt allows it; one robots.txt lists elsewhere has
        // its say-so.
        if let Ok(url) = Url::parse(&sitemap) {
            if url.origin().ascii_serialization() == origin && robots::verdict(&robots, url.path()) != Verdict::Allowed {
                continue;
            }
        }
        let xml = match fetch(&sitemap).await {
            Ok(xml) => xml,
            Err(e) => {
                log::debug!("sitemaps: {e}");
                continue;
            }
        };
        let (is_index, locs) = parse(&xml);
        if is_index {
            queue.extend(locs);
            continue;
        }
        for loc in locs {
            let Ok(url) = Url::parse(&loc) else { continue };
            let url = url.to_string();
            if pages.len() < MAX_URLS && Url::parse(&url).map(|u| u.origin().ascii_serialization() == origin).unwrap_or(false)
                && crawl_allowed(&url) && seen_pages.insert(url.clone())
            {
                pages.push((url, sitemap.clone()));
            }
        }
    }

    let queued = queue_pages(&pages)?;
    let read = now_ms();
    crate::globals::sites::update(origin, json!({ "sitemaps_checked": read })).await?;
    Ok((queued, next_due(read)))
}

// Used by consider_queue (globals/crawl_queue.rs, commented out), which every Lighthouse node ran, so each read the
// same overdue sitemaps. Sites due a re-read are now sitemap jobs (globals/sitemap_jobs.rs), which one node takes on.
//
// /// Refreshes sites whose sitemaps are overdue, even if nothing new from them is in the queue. Returns how many URLs
// /// were queued.
// pub async fn refresh_overdue() -> Result<usize, String> {
//     let mut queued = 0;
//     for origin in crate::globals::sites::sitemaps_due(now_ms() - refresh_after_ms(), 50).await? {
//         match refresh_if_due(&origin).await {
//             Ok(n) => queued += n,
//             Err(e) => log::warn!("sitemaps: {origin}: {e}"),
//         }
//     }
//     Ok(queued)
// }

// Adds the pages that aren't in the queue yet, as `pending`, with the sitemap that listed them as the referrer.
fn queue_pages(pages: &[(String, String)]) -> Result<usize, String> {
    let mut db = crate::DB_POOL.get().map_err(|e| e.to_string())?;
    let mut queued = 0;
    for chunk in pages.chunks(500) {
        let urls: Vec<&str> = chunk.iter().map(|(url, _)| url.as_str()).collect();
        let existing: HashSet<String> = crawler_queue::table
            .filter(crawler_queue::url.eq_any(&urls))
            .select(crawler_queue::url)
            .load::<Option<String>>(&mut *db)
            .map_err(|e| e.to_string())?
            .into_iter().flatten().collect();
        let created = crate::global::get_timestamp() as i64;
        let rows: Vec<_> = chunk.iter()
            .filter(|(url, _)| !existing.contains(url))
            .map(|(url, sitemap)| (
                crawler_queue::url.eq(url.as_str()),
                crawler_queue::referrer.eq(sitemap.as_str()),
                crawler_queue::status.eq("pending"),
                crawler_queue::created.eq(created),
            ))
            .collect();
        if !rows.is_empty() {
            queued += diesel::insert_into(crawler_queue::table).values(&rows).execute(&mut *db).map_err(|e| e.to_string())?;
        }
    }
    Ok(queued)
}

// Fetches a sitemap (gzipped or not) as text, capped at MAX_SITEMAP_BYTES.
async fn fetch(url: &str) -> Result<String, String> {
    let mut response = crate::globals::outbound::get(url).await?;
    if !response.status().is_success() {
        return Err(format!("{url} returned {}", response.status()));
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| format!("couldn't read {url}: {e}"))? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_SITEMAP_BYTES {
            return Err(format!("{url} is over {} MB", MAX_SITEMAP_BYTES / 1024 / 1024));
        }
    }
    // A .xml.gz file (rather than Content-Encoding: gzip, which the client already undoes).
    if body.starts_with(&[0x1f, 0x8b]) {
        let mut unpacked = Vec::new();
        flate2::read::GzDecoder::new(body.as_slice())
            .take(MAX_SITEMAP_BYTES as u64 + 1)
            .read_to_end(&mut unpacked)
            .map_err(|e| format!("couldn't unpack {url}: {e}"))?;
        if unpacked.len() > MAX_SITEMAP_BYTES {
            return Err(format!("{url} is over {} MB unpacked", MAX_SITEMAP_BYTES / 1024 / 1024));
        }
        body = unpacked;
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Whether the sitemap is an index (listing sitemaps rather than pages), and the URLs in its <loc> elements.
fn parse(xml: &str) -> (bool, Vec<String>) {
    let is_index = xml.contains("<sitemapindex") || xml.contains(":sitemapindex");
    let mut locs = Vec::new();
    let mut rest = xml;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('>') else { break };
        let tag = &rest[..close];
        rest = &rest[close + 1..];
        // <loc> or <prefix:loc>, not </loc>.
        let name = tag.split_whitespace().next().unwrap_or("");
        if name.rsplit(':').next() != Some("loc") || name.starts_with('/') {
            continue;
        }
        let Some(end) = rest.find("</") else { break };
        let value = unescape(rest[..end].trim());
        rest = &rest[end..];
        if !value.is_empty() {
            locs.push(value);
        }
    }
    (is_index, locs)
}

fn unescape(value: &str) -> String {
    let value = value.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(value);
    value.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_urlsets() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>https://example.com/</loc><lastmod>2026-01-01</lastmod></url>
  <url><loc>
    https://example.com/a?x=1&amp;y=2
  </loc></url>
  <url><loc><![CDATA[https://example.com/b]]></loc></url>
</urlset>"#;
        let (is_index, locs) = parse(xml);
        assert!(!is_index);
        assert_eq!(locs, vec!["https://example.com/", "https://example.com/a?x=1&y=2", "https://example.com/b"]);
    }

    #[test]
    fn reads_indexes_and_prefixed_tags() {
        let xml = r#"<sm:sitemapindex xmlns:sm="http://www.sitemaps.org/schemas/sitemap/0.9">
  <sm:sitemap><sm:loc>https://example.com/sitemap-1.xml.gz</sm:loc></sm:sitemap>
</sm:sitemapindex>"#;
        let (is_index, locs) = parse(xml);
        assert!(is_index);
        assert_eq!(locs, vec!["https://example.com/sitemap-1.xml.gz"]);
    }
}
