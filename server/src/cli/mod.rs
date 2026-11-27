//! Command-line interface for the single `lighthouse` binary.
//!
//! With no subcommand (or `serve`) it runs the API server. `crawler` shells out
//! to Docker and never touches the server's runtime, so it's cheap to run
//! anywhere. The account commands use the same config and database as the
//! server, e.g.:
//!
//!   cargo run -- --config ../example/lighthouse-dev-config.toml create-account someone@example.com

use clap::{Parser, Subcommand};

pub mod account;
pub mod crawler;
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
    /// Set up and manage the page crawler.
    Crawler(crawler::CrawlerArgs),
    /// Create an account (works with signups closed: [access] allow_signup = false).
    CreateAccount(account::CreateAccountArgs),
    /// Set a new password for an account and sign it out everywhere.
    ResetPassword(account::ResetPasswordArgs),
}
