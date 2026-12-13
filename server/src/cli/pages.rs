//! `lighthouse pages` — the crawled pages in the search index (`lighthouse-index`, written by
//! endpoints/native_api/crawler.rs, with each page's URL as its id): list them, or remove ones that shouldn't be
//! searchable.

use anyhow::{bail, Context, Result};
use clap::{ArgGroup, Args, Subcommand};
use opensearch::http::response::Response;
use opensearch::params::{Conflicts, Refresh};
use opensearch::{CountParts, DeleteByQueryParts, DeleteParts, SearchParts};
use serde_json::{json, Value};

use super::crawl::{host_of, normalise};
use crate::ES;

const INDEX: &str = "lighthouse-index";
// How many of the pages a removal would delete it shows before asking.
const EXAMPLES: usize = 10;

#[derive(Args)]
pub struct PagesArgs {
    #[command(subcommand)]
    pub command: PagesCommand,
}

#[derive(Subcommand)]
pub enum PagesCommand {
    /// List indexed pages, most recently indexed first.
    List(ListArgs),
    /// Remove pages from the search index: the URLs given, or every one matching --prefix and/or --site.
    Remove(RemoveArgs),
}

#[derive(Args)]
pub struct Filter {
    /// Only pages whose URL starts with this, exactly as written (case matters), e.g. https://en.wikipedia.org/w/.
    /// URLs longer than 256 characters can't be matched this way.
    #[arg(long)]
    pub prefix: Option<String>,

    /// Only pages on this site: a host, e.g. en.wikipedia.org (not its subdomains), or a URL on it.
    #[arg(long)]
    pub site: Option<String>,
}

#[derive(Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub filter: Filter,

    /// How many pages to show.
    #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(i64).range(1..=10_000))]
    pub limit: i64,
}

#[derive(Args)]
#[command(group(ArgGroup::new("which").required(true).multiple(true).args(["urls", "prefix", "site"])))]
pub struct RemoveArgs {
    /// URLs of the pages to remove.
    #[arg(conflicts_with_all = ["prefix", "site"])]
    pub urls: Vec<String>,

    #[command(flatten)]
    pub filter: Filter,

    /// Don't ask before removing by --prefix or --site.
    #[arg(long, short)]
    pub yes: bool,
}

pub fn run(args: PagesArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("Failed to start the async runtime")?;
    match args.command {
        PagesCommand::List(args) => runtime.block_on(list(args)),
        PagesCommand::Remove(args) => runtime.block_on(remove(args)),
    }
}

async fn list(args: ListArgs) -> Result<()> {
    let query = query(&args.filter)?;
    let total = count(&query).await?;
    if total == 0 {
        println!("No indexed pages{}", if args.filter.prefix.is_some() || args.filter.site.is_some() { " match" } else { "" });
        return Ok(());
    }
    let urls = urls(&query, args.limit).await?;
    println!("{total} page(s)\n");
    for url in &urls {
        println!("{url}");
    }
    if (urls.len() as u64) < total {
        println!("\n(showing {} of {total}; --limit shows more)", urls.len());
    }
    Ok(())
}

async fn remove(args: RemoveArgs) -> Result<()> {
    if !args.urls.is_empty() {
        // Check them all before removing any.
        let urls: Vec<String> = args.urls.iter().map(|url| normalise(url)).collect::<Result<_>>()?;
        for url in urls {
            let response = ES.delete(DeleteParts::IndexId(INDEX, &url))
                .refresh(Refresh::True)
                .send().await
                .with_context(|| format!("Couldn't remove {url}"))?;
            match body(response, &format!("remove {url}")).await? {
                Some(_) => println!("Removed {url}"),
                None => println!("Not in the index: {url}"),
            }
        }
        return Ok(());
    }

    let query = query(&args.filter)?;
    let total = count(&query).await?;
    if total == 0 {
        println!("No indexed pages match");
        return Ok(());
    }
    if !args.yes {
        println!("{total} page(s) match:");
        let examples = urls(&query, EXAMPLES as i64).await?;
        for url in &examples {
            println!("  {url}");
        }
        if (examples.len() as u64) < total {
            println!("  ... and {} more", total - examples.len() as u64);
        }
        if !super::system::confirm(
            &format!("Remove {total} page(s) from the search index?"),
            &format!("This would remove {total} page(s). Pass --yes to remove them without asking."),
        )? {
            println!("Nothing removed");
            return Ok(());
        }
    }

    let response = ES.delete_by_query(DeleteByQueryParts::Index(&[INDEX]))
        .body(json!({ "query": query }))
        // A page being re-indexed meanwhile is skipped rather than failing the rest.
        .conflicts(Conflicts::Proceed)
        .refresh(true)
        .send().await
        .context("Couldn't remove pages from the search index")?;
    let removed = body(response, "remove pages").await?.and_then(|body| body["deleted"].as_u64()).unwrap_or(0);
    println!("Removed {removed} page(s)");
    Ok(())
}

// The pages `filter` matches, as an OpenSearch query. Both fields are the dynamic mapping's untokenised copies.
fn query(filter: &Filter) -> Result<Value> {
    let mut clauses: Vec<Value> = Vec::new();
    if let Some(prefix) = &filter.prefix {
        clauses.push(json!({ "prefix": { "url.keyword": prefix.trim() } }));
    }
    if let Some(site) = &filter.site {
        clauses.push(json!({ "term": { "host.keyword": host_of(site)? } }));
    }
    Ok(if clauses.is_empty() { json!({ "match_all": {} }) } else { json!({ "bool": { "filter": clauses } }) })
}

// How many pages `query` matches.
async fn count(query: &Value) -> Result<u64> {
    let response = ES.count(CountParts::Index(&[INDEX]))
        .body(json!({ "query": query }))
        .send().await
        .context("Couldn't count pages in the search index")?;
    Ok(body(response, "count pages").await?.and_then(|body| body["count"].as_u64()).unwrap_or(0))
}

// The URLs of up to `limit` pages `query` matches, most recently indexed first.
async fn urls(query: &Value, limit: i64) -> Result<Vec<String>> {
    let response = ES.search(SearchParts::Index(&[INDEX]))
        .body(json!({ "query": query, "size": limit, "sort": [{ "indexed": "desc" }], "_source": false }))
        .send().await
        .context("Couldn't read the search index")?;
    let Some(body) = body(response, "read the search index").await? else { return Ok(Vec::new()) };
    Ok(body["hits"]["hits"].as_array().into_iter().flatten()
        .filter_map(|hit| hit["_id"].as_str().map(str::to_string))
        .collect())
}

// A response's JSON body, or None for a 404 (no such page, or no index because nothing's been crawled yet).
async fn body(response: Response, what: &str) -> Result<Option<Value>> {
    let status = response.status_code();
    if status.as_u16() == 404 {
        return Ok(None);
    }
    let body: Value = response.json().await.with_context(|| format!("Couldn't {what}"))?;
    if !status.is_success() {
        bail!("Couldn't {what} ({status}): {body}");
    }
    Ok(Some(body))
}
