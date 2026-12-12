// Per-site crawl state, kept in OpenSearch (the `lighthouse-sites` index, one document per origin, e.g.
// "https://example.com"):
//
//   robots_status    "rules" (robots_body holds the file) or "unrestricted" (the site has none)
//   robots_body      the robots.txt as fetched
//   robots_fetched   when it was fetched, ms since the epoch (globals/robots.rs)
//   sitemaps_checked when its sitemaps were last read, ms since the epoch (globals/sitemaps.rs)
//
// Kept in OpenSearch rather than memory so it survives restarts and is shared by every Lighthouse server.

use std::sync::atomic::{AtomicBool, Ordering};

use opensearch::indices::{IndicesCreateParts, IndicesExistsParts};
use opensearch::{GetParts, SearchParts, UpdateParts};
use serde_json::{json, Value};

use crate::ES;

pub const INDEX: &str = "lighthouse-sites";

static INDEX_READY: AtomicBool = AtomicBool::new(false);

// Creates the index (with robots_body stored but not searched) if it isn't there.
async fn ensure_index() -> Result<(), String> {
    if INDEX_READY.load(Ordering::Relaxed) {
        return Ok(());
    }
    let exists = ES.indices().exists(IndicesExistsParts::Index(&[INDEX])).send().await.map_err(|e| e.to_string())?.status_code();
    // Only a 404 means it's missing: anything else (e.g. a 403 for a user without indices:admin/get) isn't a reason
    // to try creating it.
    if exists.as_u16() != 404 && !exists.is_success() {
        return Err(format!("couldn't check the {INDEX} index exists ({exists})"));
    }
    if exists.as_u16() == 404 {
        let response = ES.indices().create(IndicesCreateParts::Index(INDEX))
            .body(json!({
                "mappings": {
                    "dynamic": false,
                    "properties": {
                        "origin": { "type": "keyword" },
                        "robots_status": { "type": "keyword" },
                        "robots_body": { "type": "text", "index": false },
                        "robots_fetched": { "type": "long" },
                        "sitemaps_checked": { "type": "long" }
                    }
                }
            }))
            .send().await.map_err(|e| e.to_string())?;
        let status = response.status_code();
        let body = response.text().await.unwrap_or_default();
        // Another server may have just created it.
        if !status.is_success() && !body.contains("resource_already_exists_exception") {
            return Err(format!("couldn't create the {INDEX} index ({status}): {body}"));
        }
    }
    INDEX_READY.store(true, Ordering::Relaxed);
    Ok(())
}

/// The site's document, or None if there isn't one yet.
pub async fn get(origin: &str) -> Result<Option<Value>, String> {
    let response = ES.get(GetParts::IndexId(INDEX, origin)).send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if status.as_u16() == 404 {
        return Ok(None);
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't read {origin} from {INDEX} ({status}): {body}"));
    }
    Ok(Some(body["_source"].clone()))
}

/// Sets `fields` on the site's document, creating it if needed.
pub async fn update(origin: &str, fields: Value) -> Result<(), String> {
    ensure_index().await?;
    let mut doc = fields;
    doc["origin"] = json!(origin);
    let response = ES.update(UpdateParts::IndexId(INDEX, origin))
        .body(json!({ "doc": doc, "doc_as_upsert": true }))
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("couldn't update {origin} in {INDEX} ({status}): {body}"));
    }
    Ok(())
}

/// Origins whose sitemaps were last read before `before_ms` (at most `limit` of them).
pub async fn sitemaps_due(before_ms: i64, limit: i64) -> Result<Vec<String>, String> {
    let response = ES.search(SearchParts::Index(&[INDEX]))
        .body(json!({
            "size": limit,
            "query": { "range": { "sitemaps_checked": { "lt": before_ms } } },
            "_source": ["origin"]
        }))
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if status.as_u16() == 404 {
        return Ok(Vec::new());
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't search {INDEX} ({status}): {body}"));
    }
    Ok(body["hits"]["hits"].as_array().into_iter().flatten()
        .filter_map(|hit| hit["_source"]["origin"].as_str().map(str::to_string))
        .collect())
}
