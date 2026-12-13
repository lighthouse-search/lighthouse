use std::collections::HashMap;

use diesel::prelude::*;
use crate::tables::*;

use serde::{Serialize, Deserialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize)]
pub struct Config {
    // [motd] in the config: the message of the day on the home page.
    pub motd: Option<ConfigMotd>,
    // [image] in the config: the background photo and its credit.
    pub image: Option<ConfigImage>,
    pub database: Option<ConfigDatabase>,
    pub smtp: Option<ConfigSmtp>,
    pub access: Option<ConfigAccess>,
    // The search backend: one of [elasticsearch] or [opensearch], see globals/search.rs.
    pub elasticsearch: Option<ConfigSearch>,
    pub opensearch: Option<ConfigSearch>,
    // [crawl] in the config, see globals/crawl_queue.rs.
    pub crawl: Option<ConfigCrawl>,
    // [profiles] in the config, see globals/wikipedia.rs.
    pub profiles: Option<ConfigProfiles>,
    // [[crawler]] entries, one per crawler VPS (added by `lighthouse crawler keygen`).
    #[serde(default)]
    pub crawler: Vec<ConfigCrawler>
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConfigDatabase {
    pub mysql: Option<ConfigDatabaseMysql>,
    pub s3: Option<ConfigDatabaseS3>
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConfigDatabaseMysql {
    pub hostname: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password_env: Option<String>,
    pub database: Option<String>
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConfigDatabaseS3 {
    pub access_key_id: Option<String>,
    pub secret_access_key_env: Option<String>,
    pub endpoint_url: Option<String>,
    pub region: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConfigSmtp {
    pub host: Option<String>,
    pub username: Option<String>,
    pub password_env: Option<String>,
    pub port: Option<u16>,
    pub from_alias: Option<String>,
    pub from_header: Option<String>,
    pub reply_to_address: Option<String>
}

// [elasticsearch] or [opensearch] in the config, see globals/search.rs.
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigSearch {
    pub host: Option<String>,
    pub username: Option<String>,
    // The environment variable holding the password (passwords are never stored in the config).
    pub password_env: Option<String>,
    // A private CA to validate the backend's certificate against, instead of the system trust store.
    pub ca_cert_path: Option<String>,
}

// The message of the day, shown under the search box on the home page, from [motd] in the config:
//
//   [motd]
//   content = """
//   This instance is a demo.
//   - Lines starting "- " become bullet points.
//   """
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigMotd {
    pub content: Option<String>,
}

// The photo behind the home page, the topbar and the sign-in pages, from [image] in the config:
//
//   [image]
//   image = "https://images.unsplash.com/photo-..."
//   credit_link = "https://unsplash.com/photos/..."   # optional: where the credit links to
//   credit_name = "The photographer"                  # optional: "Photo by <credit_name>" on the home page
//
// Without an image, it's the default photo below, with its credit. With one, the credit is only what's given here: the
// default credit is for the default photo. image = "" means no photo, leaving a plain dark background.
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigImage {
    pub image: Option<String>,
    pub credit_link: Option<String>,
    pub credit_name: Option<String>,
}

pub const DEFAULT_IMAGE: &str = "https://images.unsplash.com/photo-1553563777-e7f319af6b47?q=80&w=1770&auto=format&fit=crop&ixlib=rb-4.1.0&ixid=M3wxMjA3fDB8MHxwaG90by1wYWdlfHx8fGVufDB8fHx8fA%3D%3D";
pub const DEFAULT_IMAGE_CREDIT_LINK: &str = "https://unsplash.com/photos/gray-seal-rHmn-CYiMlo";
pub const DEFAULT_IMAGE_CREDIT_NAME: &str = "Shannon VanDenHeuvel";

// [access] in the config, see globals/access.rs.
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigAccess {
    #[serde(default)]
    pub require_signin: bool,
    #[serde(default = "default_true")]
    pub allow_signup: bool,
}

// What gets crawled, from [crawl] in the config:
//
//   [crawl]
//   allowed_domains = ["en.wikipedia.org", "example.com"]
//   user_agent = "LighthouseBot/1.0 (+https://lighthouse.example.com/bot)"
//   require_search_signal = false
//   robots_cache_hours = 24
//   sitemap_refresh_hours = 168
//   sitemap_capacity = 2
//
// A domain covers its subdomains too. Without allowed_domains, any site can be crawled; with it, only those.
// user_agent is what the crawlers' browser identifies as (default "LighthouseBot/1.0"). It's sent to crawlers with
// each job, so changing it only takes a server restart. Sites are only crawled where robots.txt allows it, and not
// where its Content-Signal doesn't say search=yes; with require_search_signal, only sites whose robots.txt says
// search=yes are crawled (see globals/robots.rs).
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigCrawl {
    pub allowed_domains: Option<Vec<String>>,
    pub user_agent: Option<String>,
    #[serde(default)]
    pub require_search_signal: bool,
    // How long a site's robots.txt is cached (in OpenSearch) before it's fetched again. Default 24.
    pub robots_cache_hours: Option<u64>,
    // How often a site's sitemaps are read again for new pages. Default 168 (a week).
    pub sitemap_refresh_hours: Option<u64>,
    // How many sites' sitemaps this node reads at once (globals/sitemap_jobs.rs). Default 2.
    pub sitemap_capacity: Option<usize>,
}

// A crawler VPS allowed to claim crawl jobs and hand out crawl tokens, see globals/crawl_token.rs. It signs with the
// private half of public_key (a raw 32-byte ed25519 key, base64).
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigCrawler {
    pub id: String,
    pub public_key: String,
}

// [profiles] in the config, see globals/wikipedia.rs.
#[derive(Clone, Debug, Deserialize)]
pub struct ConfigProfiles {
    // Look searches up on Wikipedia (which sends them there) for the profile beside the results. Default true.
    #[serde(default = "default_true")]
    pub wikipedia: bool,
    // How long a search's profile (or that it has none) is cached in OpenSearch before Wikipedia is asked again.
    // Default 168 (a week).
    pub cache_hours: Option<u64>,
    // What Lighthouse identifies as to Wikimedia, with contact details (Wikimedia throttles ones without).
    pub user_agent: Option<String>,
    // Also serve profiles imported from a Wikidata dump (`lighthouse profiles import`), refreshed from Wikipedia as
    // they expire. Default false: profiles only come from Wikipedia's and Wikidata's APIs.
    #[serde(default)]
    pub import: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrawlerIndexBody {
    pub actions: Option<Vec<CrawlerIndexBodyAction>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrawlerIndexBodyAction {
    pub url: Option<String>,
    pub content: Option<CrawlerIndexBodyActionContent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrawlerIndexBodyActionContent {
    pub title: Option<String>,
    pub text: Option<String>,
    pub urls: Option<Vec<String>>,
    pub metatag: Option<Value>,
    pub linktag: Option<HashMap<String, Vec<String>>>
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminIndexUpdateBody {
    pub actions: Option<Vec<AdminIndexUpdateAction>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminIndexUpdateAction {
    pub action: Option<String>,
    pub id: Option<String>,
    pub url: Option<Vec<String>>
}

// Internal structs
pub struct Headers {
    pub headers_map: HashMap<String, String>,
}

// Who's making the request: the device whose signature verified, and its account. See globals/auth.rs.
#[derive(Clone, Debug)]
pub struct RequestAuthenticationOutput {
    pub account_id: String,
    pub device_id: String
}

// A signed-in account with accounts.admin set. Taking this instead of RequestAuthenticationOutput makes a handler
// admin-only: anyone else gets a 403 (main.rs).
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct AdminAuthenticationOutput {
    pub account_id: String,
    pub device_id: String
}

// A request signed by a crawler VPS's key (keyid "crawler:<id>"). See globals/auth.rs.
#[derive(Clone, Debug)]
pub struct CrawlerAuthenticationOutput {
    pub crawler_id: String
}

#[derive(Debug, Clone, Deserialize, Serialize, Queryable, Insertable, Selectable, QueryableByName, Identifiable)]
#[diesel(table_name = accounts)]
pub struct Accounts {
    pub id: String,
    pub name: Option<String>,
    pub username: Option<String>,
    pub email: Option<String>,
    pub profile_pic: Option<String>,
    pub pronouns: Option<String>,
    pub created: Option<i64>,
    pub locked: Option<bool>,
    pub suspended: Option<bool>,
    pub admin: bool,
}

impl Accounts {
    pub fn is_suspended(&self) -> bool {
        self.suspended == Some(true)
    }
}

fn split_pronouns(pronouns: Option<String>) -> Vec<String> {
    match pronouns {
        Some(pronouns) => pronouns.split('/').map(|s| s.trim().to_string()).collect(),
        None => Vec::new()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AccountsAdmin {
    pub id: String,
    pub name: Option<String>,
    pub username: Option<String>,
    pub profile_pic: Option<String>,
    pub pronouns: Vec<String>,
    pub created: Option<i64>,
    pub email: Option<String>
}

impl From<Accounts> for AccountsAdmin {
    fn from(account: Accounts) -> Self {
        AccountsAdmin {
            id: account.id,
            name: account.name,
            username: account.username,
            profile_pic: Some(account.profile_pic.unwrap_or("/default-pfp.png".to_string())),
            pronouns: split_pronouns(account.pronouns),
            created: account.created,
            email: account.email
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AccountsMe {
    pub id: String,
    pub name: Option<String>,
    pub username: Option<String>,
    pub profile_pic: Option<String>,
    pub pronouns: Vec<String>,
    pub created: Option<i64>,
    pub email: Option<String>,
}

impl From<Accounts> for AccountsMe {
    fn from(account: Accounts) -> Self {
        AccountsMe {
            id: account.id,
            name: account.name,
            username: account.username,
            profile_pic: Some(account.profile_pic.unwrap_or("/default-pfp.png".to_string())),
            pronouns: split_pronouns(account.pronouns),
            created: account.created,
            email: account.email
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Queryable, Insertable, Selectable, QueryableByName)]
#[diesel(table_name = crawler_queue)]
pub struct CrawlerQueue {
    pub id: i64,
    pub url: Option<String>,
    pub referrer: Option<String>,
    pub status: Option<String>,
    pub crawling_node: Option<String>,
    pub crawling_since: Option<i64>,
    pub created: i64,
    pub depth: Option<i32>
}

#[derive(Debug, Clone, Deserialize, Serialize, Queryable, Insertable, Selectable, QueryableByName, Identifiable)]
#[diesel(table_name = device)]
pub struct Device {
    pub id: String,
    pub account_id: String,
    pub name: Option<String>,
    pub public_key: String,
    pub created: i64
}

#[derive(Debug, Clone, Deserialize)]
pub struct UrlQueue {
    pub url: String,
    pub referrer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub url: String,
    pub title: Option<String>,
    pub text: Option<String>,
    // Ranges of `text` matching the search, as [start, end) UTF-16 offsets (see globals/text.rs).
    pub highlights: Vec<[usize; 2]>,
    pub favicon: Option<String>
}
