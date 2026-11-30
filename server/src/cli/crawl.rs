//! `lighthouse crawl <url>...` — add URLs to the crawl queue, using the same
//! config and database as the server.

use anyhow::{bail, Context, Result};
use clap::Args;
use url::Url;

use crate::globals::crawl_queue::{self, Enqueued};
use crate::globals::robots::{self, Verdict};

#[derive(Args)]
pub struct CrawlArgs {
    /// URLs to crawl (http or https). Ones crawled before are crawled again.
    #[arg(required = true)]
    pub urls: Vec<String>,
}

pub fn crawl(args: CrawlArgs) -> Result<()> {
    // Check them all before queuing any, so a typo doesn't leave the batch half done.
    let mut urls: Vec<String> = Vec::new();
    for url in &args.urls {
        let parsed = Url::parse(url.trim()).with_context(|| format!("\"{url}\" isn't a URL (include http:// or https://)"))?;
        // Stored the way browsers write it, which is how crawled pages report their links.
        let url = parsed.to_string();
        if !crawl_queue::crawl_allowed(&url) {
            bail!("{url} can't be crawled: it has to be an http(s) URL without credentials, on a site in [crawl] allowed_domains (if the config has one).");
        }
        urls.push(url);
    }

    // And that their sites' robots.txt allows crawling them.
    let runtime = tokio::runtime::Runtime::new().context("Failed to start the async runtime")?;
    for url in &urls {
        match runtime.block_on(robots::check(url)) {
            Verdict::Allowed => {}
            Verdict::Disallowed(reason) => bail!("{url} can't be crawled: {reason}."),
            Verdict::Unreachable(reason) => bail!("{url} can't be crawled right now: {reason}. Try again later."),
        }
    }

    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;
    for url in urls {
        match crawl_queue::enqueue(&mut db, &url).with_context(|| format!("Couldn't queue {url}"))? {
            Enqueued::Added => println!("Queued {url}"),
            Enqueued::Requeued => println!("Queued {url} (crawled before; it'll be crawled again)"),
            Enqueued::AlreadyQueued(status) => println!("Already queued: {url} ({status})"),
        }
    }

    // A new site's sitemaps (or ones due a re-read) are read too, and their pages queued for consideration.
    let mut origins: Vec<String> = args_origins(&args.urls);
    origins.dedup();
    for origin in origins {
        match runtime.block_on(crate::globals::sitemaps::refresh_if_due(&origin)) {
            Ok(0) => {}
            Ok(n) => println!("Queued {n} URL(s) from {origin}'s sitemaps"),
            Err(e) => eprintln!("[warn] Couldn't read {origin}'s sitemaps: {e}"),
        }
    }
    Ok(())
}

// The distinct origins ("https://example.com") of the given URLs.
fn args_origins(urls: &[String]) -> Vec<String> {
    let mut origins: Vec<String> = urls.iter()
        .filter_map(|url| Url::parse(url.trim()).ok())
        .map(|url| url.origin().ascii_serialization())
        .collect();
    origins.sort();
    origins
}
