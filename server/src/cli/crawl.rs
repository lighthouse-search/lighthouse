//! `lighthouse crawl <url>...` — add URLs to the crawl queue, using the same
//! config and database as the server.

use anyhow::{bail, Context, Result};
use clap::Args;
use url::Url;

use crate::globals::crawl_queue::{self, Enqueued};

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

    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;
    for url in urls {
        match crawl_queue::enqueue(&mut db, &url).with_context(|| format!("Couldn't queue {url}"))? {
            Enqueued::Added => println!("Queued {url}"),
            Enqueued::Requeued => println!("Queued {url} (crawled before; it'll be crawled again)"),
            Enqueued::AlreadyQueued(status) => println!("Already queued: {url} ({status})"),
        }
    }
    Ok(())
}
