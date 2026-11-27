use std::collections::HashMap;

use diesel::prelude::*;
use crate::tables::*;

use serde::{Serialize, Deserialize};
use serde_json::Value;

#[derive(Clone, Debug, Deserialize)]
pub struct Config {
    pub database: Option<Config_database>,
    pub smtp: Option<Config_smtp>,
    pub access: Option<Config_access>
}

#[derive(Clone, Debug, Deserialize)]
pub struct Config_database {
    pub mysql: Option<Config_database_mysql>,
    pub s3: Option<Config_database_s3>
}

#[derive(Clone, Debug, Deserialize)]
pub struct Config_database_mysql {
    pub hostname: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password_env: Option<String>,
    pub database: Option<String>
}

#[derive(Clone, Debug, Deserialize)]
pub struct Config_database_s3 {
    pub access_key_id: Option<String>,
    pub secret_access_key_env: Option<String>,
    pub endpoint_url: Option<String>,
    pub region: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Config_smtp {
    pub host: Option<String>,
    pub username: Option<String>,
    pub password_env: Option<String>,
    pub port: Option<u16>,
    pub from_alias: Option<String>,
    pub from_header: Option<String>,
    pub reply_to_address: Option<String>
}

// [access] in the config, see globals/access.rs.
#[derive(Clone, Debug, Deserialize)]
pub struct Config_access {
    #[serde(default)]
    pub require_signin: bool,
    #[serde(default = "default_true")]
    pub allow_signup: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crawler_index_body {
    pub actions: Option<Vec<Crawler_index_body_action>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crawler_index_body_action {
    pub url: Option<String>,
    pub content: Option<Crawler_index_body_action_content>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Crawler_index_body_action_content {
    pub title: Option<String>,
    pub text: Option<String>,
    pub urls: Option<Vec<String>>,
    pub metatag: Option<Value>,
    pub linktag: Option<HashMap<String, Vec<String>>>
}

#[derive(Clone, Debug, Deserialize)]
pub struct Admin_index_update_body {
    pub actions: Option<Vec<Admin_index_update_action>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Admin_index_update_action {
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
pub struct Request_authentication_output {
    pub account_id: String,
    pub device_id: String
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
pub struct Accounts_admin {
    pub id: String,
    pub name: Option<String>,
    pub username: Option<String>,
    pub profile_pic: Option<String>,
    pub pronouns: Vec<String>,
    pub created: Option<i64>,
    pub email: Option<String>
}

impl From<Accounts> for Accounts_admin {
    fn from(account: Accounts) -> Self {
        Accounts_admin {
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
pub struct Accounts_me {
    pub id: String,
    pub name: Option<String>,
    pub username: Option<String>,
    pub profile_pic: Option<String>,
    pub pronouns: Vec<String>,
    pub created: Option<i64>,
    pub email: Option<String>,
}

impl From<Accounts> for Accounts_me {
    fn from(account: Accounts) -> Self {
        Accounts_me {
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
pub struct Crawler_queue {
    pub id: i64,
    pub url: Option<String>,
    pub referrer: Option<String>,
    pub status: Option<String>,
    pub crawling_node: Option<String>,
    pub crawling_since: Option<i64>,
    pub created: i64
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
    pub favicon: Option<String>
}
