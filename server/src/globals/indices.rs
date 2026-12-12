// Lighthouse's own OpenSearch indices, besides the search index: lighthouse-profiles (globals/wikipedia.rs),
// lighthouse-sites (globals/sites.rs) and lighthouse-profiles-imported (globals/profile_import.rs). Each is created with
// its mappings, which keep what's only stored (profiles, robots.txt files) out of the search engine.
//
// The server only needs to read and write documents in them (e.g. a DigitalOcean user with readwrite on lighthouse-*),
// so it never asks whether one exists: that's index metadata, which needs more. Before its first write to one it runs
// an empty search instead, which any user that can read it may. If the index is missing, the server creates it if its
// user may, and otherwise logs it and skips writes to it, rather than letting the write create it without its mappings.
// Reads of a missing index are logged too, and find nothing. `lighthouse indices create --username <admin>` creates
// them all as another user.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use opensearch::http::response::Response;
use opensearch::indices::IndicesCreateParts;
use opensearch::{OpenSearch, SearchParts};
use serde_json::{json, Value};

use crate::global::now_ms;
use crate::globals::{profile_import, sites, wikipedia};
use crate::ES;

// How long a missing index is left before it's looked for (and logged) again, so it's not on every write.
const RECHECK_MS: i64 = 10 * 60 * 1000;

pub struct Index {
    pub name: &'static str,
    mappings: fn() -> Value,
    ready: AtomicBool,
    // When to look for it again after finding it missing, ms since the epoch.
    next_check: AtomicI64,
    last_logged: AtomicI64,
}

/// Every one of them, for `lighthouse indices create`.
pub fn all() -> [&'static Index; 3] {
    [&wikipedia::CACHE, &sites::SITES, &profile_import::IMPORTED]
}

impl Index {
    pub const fn new(name: &'static str, mappings: fn() -> Value) -> Index {
        Index { name, mappings, ready: AtomicBool::new(false), next_check: AtomicI64::new(0), last_logged: AtomicI64::new(i64::MIN) }
    }

    /// Whether the index is there to write to, creating it if it's missing and the server's user may. If it can't, it's
    /// logged and false: skip the write, and it's looked for again after RECHECK_MS.
    pub async fn ready(&self) -> Result<bool, String> {
        if self.ready.load(Ordering::Relaxed) {
            return Ok(true);
        }
        if now_ms() < self.next_check.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let response = ES.search(SearchParts::Index(&[self.name]))
            .body(json!({ "size": 0 }))
            .send().await.map_err(|e| e.to_string())?;
        let status = response.status_code();
        if status.is_success() {
            self.ready.store(true, Ordering::Relaxed);
            return Ok(true);
        }
        let body = response.text().await.unwrap_or_default();
        if !is_missing(&body) {
            // Some providers (DigitalOcean) answer 403, not 404, for an index that isn't there yet.
            self.next_check.store(now_ms() + RECHECK_MS, Ordering::Relaxed);
            return Err(format!(
                "couldn't check the {} index ({status}): {body}. If it doesn't exist yet, create it with \
                 `lighthouse indices create --username <admin>`; writes to it are skipped until then.",
                self.name
            ));
        }
        self.log_missing();
        match self.create(&ES).await {
            Ok(_) => {
                log::info!("created the {} index", self.name);
                self.ready.store(true, Ordering::Relaxed);
                Ok(true)
            }
            Err(e) => {
                log::warn!("{e}. Writes to it are skipped until it's created, e.g. with `lighthouse indices create --username <admin>`.");
                self.next_check.store(now_ms() + RECHECK_MS, Ordering::Relaxed);
                Ok(false)
            }
        }
    }

    /// For a read that got a 404, which is either a document that isn't there or the whole index: logs the latter (and
    /// writes look for it again).
    pub async fn not_found(&self, response: Response) {
        if is_missing(&response.text().await.unwrap_or_default()) {
            self.ready.store(false, Ordering::Relaxed);
            self.log_missing();
        }
    }

    /// Creates the index with its mappings as `client`'s user: true if it did, false if it was already there.
    pub async fn create(&self, client: &OpenSearch) -> Result<bool, String> {
        let response = client.indices().create(IndicesCreateParts::Index(self.name))
            .body(json!({ "mappings": (self.mappings)() }))
            .send().await.map_err(|e| e.to_string())?;
        let status = response.status_code();
        if status.is_success() {
            return Ok(true);
        }
        let body = response.text().await.unwrap_or_default();
        // Including when another server has just created it.
        if body.contains("resource_already_exists_exception") {
            return Ok(false);
        }
        Err(format!("couldn't create the {} index ({status}): {body}", self.name))
    }

    // Once every RECHECK_MS at most.
    fn log_missing(&self) {
        let now = now_ms();
        if now.saturating_sub(self.last_logged.load(Ordering::Relaxed)) >= RECHECK_MS {
            self.last_logged.store(now, Ordering::Relaxed);
            log::warn!("the {} index is missing", self.name);
        }
    }
}

fn is_missing(body: &str) -> bool {
    body.contains("index_not_found_exception")
}
