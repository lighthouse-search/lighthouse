//! Command-line interface for the single `lighthouse` binary.
//!
//! With no subcommand (or `serve`) it runs the API server. `crawler` manages
//! crawler keys (`keygen`, which edits the config file) and runs crawler VPSs,
//! which shell out to Docker and never touch the server's runtime. The account
//! commands use the same config and database as the server, e.g.:
//!
//!   cargo run -- config=../example/lighthouse-dev-config.toml create-account someone@example.com
//!
//! `config=<path>` is rewritten to `--config=<path>` before clap sees it (`args()` in main.rs).

use clap::{Parser, Subcommand};

pub mod account;
pub mod crawl;
pub mod crawler;
mod crawler_agent;
mod crawler_network;
pub mod indices;
pub mod pages;
pub mod profiles;
mod system;

#[derive(Parser)]
#[command(
    name = "lighthouse",
    version,
    about = "Lighthouse — search server and operations CLI"
)]
pub struct Cli {
    /// Config file (TOML). Otherwise the whole config is read from the `lighthouse_config` environment variable.
    #[arg(long, global = true)]
    pub config: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Run the Lighthouse API server (the default when no subcommand is given).
    Serve,
    /// Add URLs to the crawl queue (`crawl list` and `crawl remove` manage what's in it).
    Crawl(crawl::CrawlArgs),
    /// Crawled pages in the search index: list them, or remove ones that shouldn't be searchable.
    Pages(pages::PagesArgs),
    /// Crawler keys, and setting up and running crawler VPSs.
    Crawler(crawler::CrawlerArgs),
    /// Create an account (works with signups closed: [access] allow_signup = false).
    CreateAccount(account::CreateAccountArgs),
    /// Set a new password for an account and sign it out everywhere.
    ResetPassword(account::ResetPasswordArgs),
    /// Make an account an admin (it can use the admin APIs), or take it away with --remove.
    SetAdmin(account::SetAdminArgs),
    /// Cached Wikipedia profiles (the panel beside search results).
    Profiles(profiles::ProfilesArgs),
    /// Lighthouse's own OpenSearch indices (the profile cache, per-site crawl state, imported profiles).
    Indices(indices::IndicesArgs),
}
