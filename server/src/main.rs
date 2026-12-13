// #[cfg(test)] mod tests;

mod routes;
mod cli;
mod global;
mod structs;
mod responses;
mod tables;
mod database;

mod endpoints {
    pub mod native_api {
        pub mod account;
        pub mod admin;
        pub mod auth;
        pub mod crawler;
        pub mod query;
    }
    pub mod opensearch;
}

pub mod globals {
    pub mod access;
    pub mod auth;
    pub mod crawl_queue;
    pub mod crawl_token;
    pub mod environment_variables;
    pub mod http_signature;
    pub mod indices;
    pub mod outbound;
    pub mod robots;
    pub mod sitemap_jobs;
    pub mod sitemaps;
    pub mod sites;
    pub mod search;
    pub mod text;
    pub mod profile_import;
    pub mod wikipedia;
}

use axum::extract::{FromRequestParts, OptionalFromRequestParts};
use axum::http::request::Parts;

use clap::Parser;
use once_cell::sync::Lazy;

use std::convert::Infallible;
use std::collections::HashMap;
use std::env;
use std::error::Error;

use crate::cli::{Cli, Command};
use crate::responses::*;
use crate::structs::*;

use diesel::MysqlConnection;
use diesel::r2d2::{self, ConnectionManager};

// Re-exported as `crate::ES` so search call sites read `ES.search(...)`.
pub use crate::globals::search::CLIENT as ES;

// Create a type alias for the connection pool
type Pool = r2d2::Pool<ConnectionManager<MysqlConnection>>;

// Create a Lazy static variable for the connection pool
static DB_POOL: Lazy<Pool> = Lazy::new(|| {
    let url = crate::database::get_default_database_url();
    // r2d2 retries failing connections quietly (its errors only reach env_logger, which the CLI doesn't start) until
    // its 30s timeout, then just says "Failed to create pool". Connecting once first fails fast, with MySQL's reason.
    if let Err(e) = <MysqlConnection as diesel::Connection>::establish(&url) {
        panic!("Couldn't connect to the database: {}", e);
    }
    let manager = ConnectionManager::<MysqlConnection>::new(url);
    r2d2::Pool::builder()
        .build(manager)
        .expect("Failed to create pool.")
});

pub static CONFIG_VALUE: Lazy<Config> = Lazy::new(|| {
    get_config().expect("Failed to get config")
});

// The command-line arguments with `config=<path>` (Sydney's style) spelled as `--config=<path>`, which clap understands.
fn args() -> Vec<String> {
    env::args()
        .map(|arg| match arg.strip_prefix("config=") {
            Some(path) => format!("--config={}", path),
            None => arg,
        })
        .collect()
}

// `config=<path>`, `--config <path>` or `--config=<path>` on the command line, e.g.
//   cargo run -- config=../example/lighthouse-dev-config.toml
// Read straight from the arguments because the config is loaded lazily, possibly before clap has run.
fn config_path_arg() -> Option<String> {
    let mut args = args().into_iter().skip(1);
    while let Some(arg) = args.next() {
        if let Some(path) = arg.strip_prefix("--config=") {
            return Some(path.to_string());
        }
        if arg == "--config" {
            return args.next();
        }
    }
    None
}

// The config file from the command line, otherwise the whole TOML from the lighthouse_config environment variable (Docker/Kubernetes).
fn get_config() -> Result<Config, Box<dyn Error>> {
    let config_value = if let Some(path) = config_path_arg() {
        println!("Using config file {}", path);
        std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read config file \"{}\": {}", path, e))?
    } else if let Ok(val) = env::var("lighthouse_config") {
        println!("Using config from the lighthouse_config environment variable");
        val
    } else {
        return Err("No config: pass config=<path> (e.g. cargo run -- config=../example/lighthouse-dev-config.toml) or set the \"lighthouse_config\" environment variable".into());
    };

    let config: Config = toml::from_str(&config_value)?;

    // Refuse example contact details in a user agent, rather than crawling (and asking Wikimedia) with them.
    let user_agents = [
        ("[crawl] user_agent", config.crawl.as_ref().and_then(|crawl| crawl.user_agent.as_deref())),
        ("[profiles] user_agent", config.profiles.as_ref().and_then(|profiles| profiles.user_agent.as_deref())),
    ];
    for (name, user_agent) in user_agents {
        if let Some(contact) = user_agent.and_then(crate::globals::robots::placeholder_contact) {
            return Err(format!("{name} still has the example contact \"{contact}\" in it. Replace it with your own email or URL: sites like Wikimedia give crawlers they can contact higher rate limits.").into());
        }
    }

    Ok(config)
}

fn main() {
    // No subcommand (or `serve`) boots the API server. The other commands run instead of it and exit.
    // RUST_LOG applies to every command, not just the server.
    env_logger::init();
    let cli = Cli::parse_from(args());
    let result = match cli.command {
        None | Some(Command::Serve) => {
            serve();
            Ok(())
        },
        Some(Command::Crawl(args)) => cli::crawl::crawl(args),
        Some(Command::Pages(args)) => cli::pages::run(args),
        Some(Command::Crawler(args)) => cli::crawler::run(args, cli.config.as_deref()),
        Some(Command::CreateAccount(args)) => cli::account::create(args),
        Some(Command::ResetPassword(args)) => cli::account::reset_password(args),
        Some(Command::SetAdmin(args)) => cli::account::set_admin(args),
        Some(Command::Profiles(args)) => cli::profiles::run(args),
        Some(Command::Indices(args)) => cli::indices::run(args),
    };

    if let Err(err) = result {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

#[tokio::main]
async fn serve() {
    // robots.txt is checked when a URL is handed to a crawler now, rather than by consider_queue in the background
    // (globals/crawl_queue.rs).
    // tokio::spawn(crate::globals::crawl_queue::consider_queue());

    // Sites' sitemaps, read as jobs shared between Lighthouse nodes.
    tokio::spawn(crate::globals::sitemap_jobs::run());

    // Previously `lighthouse_port` (still honoured), defaulting to 0.0.0.0:4459.
    let address = env::var("LIGHTHOUSE_ADDRESS")
        .ok()
        .or_else(|| env::var("lighthouse_port").ok().map(|port| format!("0.0.0.0:{}", port)))
        .unwrap_or("0.0.0.0:4459".to_string());
    let listener = tokio::net::TcpListener::bind(&address).await.expect("Failed to bind address.");
    log::info!("Listening on {}", address);

    axum::serve(listener, routes::router()).await.expect("Server error.");
}

impl<S: Send + Sync> FromRequestParts<S> for Headers {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        // Repeated headers are joined rather than the last one winning.
        let mut value: HashMap<String, String> = HashMap::new();
        for (name, header_value) in parts.headers.iter() {
            let Ok(header_value) = header_value.to_str() else { continue };
            let separator = if name == axum::http::header::COOKIE { "; " } else { ", " };
            value.entry(name.to_string())
                .and_modify(|existing| { existing.push_str(separator); existing.push_str(header_value); })
                .or_insert_with(|| header_value.to_string());
        }

        Ok(Headers { headers_map: value })
    }
}

// Lets handlers take the authenticated device as a parameter. Use Option<RequestAuthenticationOutput> for endpoints
// where signing in is optional. The signature itself is verified once per request, by the authentication middleware
// (globals/access.rs), which leaves the result in the request's extensions.
impl<S: Send + Sync> FromRequestParts<S> for RequestAuthenticationOutput {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<RequestAuthenticationOutput>().cloned().ok_or(ApiError::unauthorized())
    }
}

// Admin-only handlers take this instead: the account behind the signature has to have accounts.admin set. It's
// looked up on every request, so taking admin away applies straight away.
impl<S: Send + Sync> FromRequestParts<S> for AdminAuthenticationOutput {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        use diesel::prelude::*;
        use crate::tables::accounts;

        let auth = <RequestAuthenticationOutput as FromRequestParts<S>>::from_request_parts(parts, state).await?;
        let mut db = DB_POOL.get()?;
        let admin: Option<bool> = accounts::table
        .filter(accounts::id.eq(&auth.account_id))
        .select(accounts::admin)
        .first(&mut db)
        .optional()?;
        if admin != Some(true) {
            return Err(ApiError::forbidden("This needs an admin account."));
        }
        Ok(AdminAuthenticationOutput { account_id: auth.account_id, device_id: auth.device_id })
    }
}

impl<S: Send + Sync> OptionalFromRequestParts<S> for RequestAuthenticationOutput {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Option<Self>, Self::Rejection> {
        Ok(parts.extensions.get::<RequestAuthenticationOutput>().cloned())
    }
}

// The crawler VPS behind a request signed with a [[crawler]] key (globals/auth.rs). Only the crawler endpoints take it.
impl<S: Send + Sync> FromRequestParts<S> for CrawlerAuthenticationOutput {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<CrawlerAuthenticationOutput>().cloned().ok_or(ApiError::unauthorized())
    }
}
