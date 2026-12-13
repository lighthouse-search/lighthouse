//! `lighthouse crawl <url>...` — add URLs to the crawl queue; `crawl list` and `crawl remove` look at and delete
//! what's in it. They use the same config and database as the server.

use anyhow::{bail, Context, Result};
use clap::builder::PossibleValuesParser;
use clap::{ArgGroup, Args, Subcommand};
use diesel::dsl::count_star;
use diesel::mysql::Mysql;
use diesel::prelude::*;
use diesel::sql_types::{Bool, Nullable};
use url::Url;

use crate::globals::crawl_queue::{self, Enqueued, STATUSES};
use crate::globals::robots::{self, Verdict};
use crate::structs::CrawlerQueue;
use crate::tables::crawler_queue;

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub struct CrawlArgs {
    #[command(subcommand)]
    pub command: Option<CrawlCommand>,

    /// URLs to crawl (http or https). Ones crawled before are crawled again.
    #[arg(required = true)]
    pub urls: Vec<String>,

    /// How many links deep to follow from these pages: 0 crawls just them, 1 them and the pages they link to, and so
    /// on. Without it there's no limit, and their sites' sitemaps are read too.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(i32).range(0..))]
    pub depth: Option<i32>,
}

#[derive(Subcommand)]
pub enum CrawlCommand {
    /// List what's in the crawl queue, newest first, with how many URLs have each status.
    List(ListArgs),
    /// Remove URLs from the crawl queue: the ones given, or every one on a site and/or with a status, or --all.
    Remove(RemoveArgs),
}

#[derive(Args)]
pub struct Filter {
    /// Only URLs on this site: a host, e.g. en.wikipedia.org (not its subdomains), or a URL on it.
    #[arg(long)]
    pub site: Option<String>,

    /// Only URLs with this status.
    #[arg(long, value_parser = PossibleValuesParser::new(STATUSES))]
    pub status: Option<String>,
}

#[derive(Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub filter: Filter,

    /// How many URLs to show (0 for all of them).
    #[arg(long, default_value_t = 50)]
    pub limit: i64,
}

#[derive(Args)]
#[command(group(ArgGroup::new("which").required(true).multiple(true).args(["urls", "site", "status", "all"])))]
pub struct RemoveArgs {
    /// URLs to remove.
    #[arg(conflicts_with_all = ["site", "status", "all"])]
    pub urls: Vec<String>,

    #[command(flatten)]
    pub filter: Filter,

    /// Remove everything in the queue.
    #[arg(long, conflicts_with_all = ["site", "status"])]
    pub all: bool,

    /// Don't ask before removing by --site, --status or --all.
    #[arg(long, short)]
    pub yes: bool,
}

pub fn crawl(args: CrawlArgs) -> Result<()> {
    match args.command {
        Some(CrawlCommand::List(args)) => list(args),
        Some(CrawlCommand::Remove(args)) => remove(args),
        None => add(args.urls, args.depth),
    }
}

fn add(given: Vec<String>, depth: Option<i32>) -> Result<()> {
    // Check them all before queuing any, so a typo doesn't leave the batch half done.
    let mut urls: Vec<String> = Vec::new();
    for url in &given {
        let url = normalise(url)?;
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
        match crawl_queue::enqueue(&mut db, &url, depth).with_context(|| format!("Couldn't queue {url}"))? {
            Enqueued::Added => println!("Queued {url}"),
            Enqueued::Requeued => println!("Queued {url} (crawled before; it'll be crawled again)"),
            Enqueued::AlreadyQueued(status) => println!("Already queued: {url} ({status})"),
        }
    }

    // A depth-limited crawl stays within its depth, so it doesn't read the whole site's sitemaps.
    if depth.is_some() {
        return Ok(());
    }
    // A new site's sitemaps are read too, by whichever Lighthouse server's sitemap jobs get to it first
    // (globals/sitemap_jobs.rs); a site that already has a job keeps its schedule.
    let mut origins: Vec<String> = args_origins(&given);
    origins.dedup();
    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;
    for origin in origins {
        match crate::globals::sitemap_jobs::schedule(&mut db, &origin) {
            Ok(()) => println!("{origin}'s sitemaps will be read by the server if they haven't been lately"),
            Err(e) => eprintln!("[warn] Couldn't schedule a read of {origin}'s sitemaps: {e}"),
        }
    }
    Ok(())
}

fn list(args: ListArgs) -> Result<()> {
    let host = args.filter.site.as_deref().map(host_of).transpose()?;
    let status = args.filter.status.as_deref();
    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;

    let mut counts = crawler_queue::table.group_by(crawler_queue::status).select((crawler_queue::status, count_star())).into_boxed();
    if let Some(predicate) = matching(host.as_deref(), status) {
        counts = counts.filter(predicate);
    }
    let mut counts: Vec<(Option<String>, i64)> = counts.load(&mut db).context("Couldn't read the crawl queue")?;
    counts.sort_by_key(|(status, _)| STATUSES.iter().position(|known| Some(*known) == status.as_deref()).unwrap_or(STATUSES.len()));
    let total: i64 = counts.iter().map(|(_, count)| count).sum();
    if total == 0 {
        println!("Nothing in the queue{}", if host.is_some() || status.is_some() { " matches" } else { "" });
        return Ok(());
    }
    let summary: Vec<String> = counts.iter().map(|(status, count)| format!("{count} {}", status.as_deref().unwrap_or("no status"))).collect();
    println!("{total} URL(s): {}\n", summary.join(", "));

    let mut rows = crawler_queue::table.order(crawler_queue::id.desc()).into_boxed();
    if let Some(predicate) = matching(host.as_deref(), status) {
        rows = rows.filter(predicate);
    }
    if args.limit > 0 {
        rows = rows.limit(args.limit);
    }
    let rows: Vec<CrawlerQueue> = rows.load(&mut db).context("Couldn't read the crawl queue")?;
    println!("{:>10}  {:<11}  {:<5}  URL", "ID", "STATUS", "DEPTH");
    for row in &rows {
        let depth = row.depth.map(|depth| depth.to_string()).unwrap_or_else(|| "-".to_string());
        println!("{:>10}  {:<11}  {:<5}  {}", row.id, row.status.as_deref().unwrap_or("-"), depth, row.url.as_deref().unwrap_or_default());
    }
    if (rows.len() as i64) < total {
        println!("\n(showing {} of {total}; --limit 0 shows them all)", rows.len());
    }
    Ok(())
}

fn remove(args: RemoveArgs) -> Result<()> {
    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;

    if !args.urls.is_empty() {
        // Check them all before removing any, like adding them.
        let urls: Vec<String> = args.urls.iter().map(|url| normalise(url)).collect::<Result<_>>()?;
        for url in urls {
            let statuses: Vec<Option<String>> = crawler_queue::table
                .filter(crawler_queue::url.eq(&url))
                .select(crawler_queue::status)
                .load(&mut db)
                .with_context(|| format!("Couldn't read {url} from the queue"))?;
            if statuses.is_empty() {
                println!("Not in the queue: {url}");
                continue;
            }
            diesel::delete(crawler_queue::table.filter(crawler_queue::url.eq(&url)))
                .execute(&mut db)
                .with_context(|| format!("Couldn't remove {url}"))?;
            if statuses.iter().any(|status| status.as_deref() == Some("crawling")) {
                println!("Removed {url} (it was being crawled: that page will still be indexed, but its links won't be queued)");
            } else {
                println!("Removed {url}");
            }
        }
        return Ok(());
    }

    let host = args.filter.site.as_deref().map(host_of).transpose()?;
    let status = args.filter.status.as_deref();
    let count: i64 = match matching(host.as_deref(), status) {
        Some(predicate) => crawler_queue::table.filter(predicate).count().get_result(&mut db),
        None => crawler_queue::table.count().get_result(&mut db),
    }
    .context("Couldn't read the crawl queue")?;
    if count == 0 {
        println!("Nothing in the queue matches");
        return Ok(());
    }

    let mut which: Vec<String> = Vec::new();
    if let Some(status) = status {
        which.push(status.to_string());
    }
    which.push("URL(s)".to_string());
    if let Some(host) = &host {
        which.push(format!("on {host}"));
    }
    let which = which.join(" ");
    if !args.yes && !super::system::confirm(
        &format!("Remove {count} {which} from the crawl queue?"),
        &format!("This would remove {count} {which}. Pass --yes to remove them without asking."),
    )? {
        println!("Nothing removed");
        return Ok(());
    }

    let removed = match matching(host.as_deref(), status) {
        Some(predicate) => diesel::delete(crawler_queue::table.filter(predicate)).execute(&mut db),
        None => diesel::delete(crawler_queue::table).execute(&mut db),
    }
    .context("Couldn't remove URLs from the crawl queue")?;
    println!("Removed {removed} {which}");
    Ok(())
}

type Predicate = Box<dyn BoxableExpression<crawler_queue::table, Mysql, SqlType = Nullable<Bool>>>;

// Queued URLs on `host` (any scheme or port) and/or with `status`. None matches every URL.
fn matching(host: Option<&str>, status: Option<&str>) -> Option<Predicate> {
    let on_host: Option<Predicate> = host.map(|host| {
        let host = host.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        Box::new(
            crawler_queue::url.like(format!("http://{host}/%"))
                .or(crawler_queue::url.like(format!("https://{host}/%")))
                .or(crawler_queue::url.like(format!("http://{host}:%")))
                .or(crawler_queue::url.like(format!("https://{host}:%"))),
        ) as Predicate
    });
    let with_status: Option<Predicate> = status.map(|status| Box::new(crawler_queue::status.eq(status.to_string())) as Predicate);
    match (on_host, with_status) {
        (Some(on_host), Some(with_status)) => Some(Box::new(on_host.and(with_status))),
        (on_host, with_status) => on_host.or(with_status),
    }
}

// `url` the way the queue stores it: the way browsers write it, which is how crawled pages report their links.
pub(super) fn normalise(url: &str) -> Result<String> {
    let parsed = Url::parse(url.trim()).with_context(|| format!("\"{url}\" isn't a URL (include http:// or https://)"))?;
    Ok(parsed.to_string())
}

// The host `site` names ("en.wikipedia.org", or a URL on it), written the way queued URLs write it.
pub(super) fn host_of(site: &str) -> Result<String> {
    let site = site.trim();
    let url = if site.contains("://") { Url::parse(site) } else { Url::parse(&format!("http://{site}")) };
    url.ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .with_context(|| format!("\"{site}\" isn't a site (e.g. en.wikipedia.org)"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_are_hosts_or_urls_on_them() {
        assert_eq!(host_of("en.wikipedia.org").unwrap(), "en.wikipedia.org");
        assert_eq!(host_of(" Example.COM ").unwrap(), "example.com");
        assert_eq!(host_of("example.com:8080/page").unwrap(), "example.com");
        assert_eq!(host_of("https://en.wikipedia.org/wiki/Lighthouse").unwrap(), "en.wikipedia.org");
        assert!(host_of("").is_err());
    }
}
