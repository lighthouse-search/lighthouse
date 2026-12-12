// Per-site crawl state, kept in OpenSearch (the `lighthouse-sites` index, one document per origin, e.g.
// "https://example.com"):
//
//   robots_status    "rules" (robots_body holds the file) or "unrestricted" (the site has none)
//   robots_body      the robots.txt as fetched
//   robots_fetched   when it was fetched, ms since the epoch (globals/robots.rs)
//   sitemaps_checked when its sitemaps were last read, ms since the epoch (globals/sitemaps.rs)
//
// Kept in OpenSearch rather than memory so it survives restarts and is shared by every Lighthouse server.

use opensearch::{GetParts, SearchParts, UpdateParts};
use serde_json::{json, Value};

use crate::globals::indices::Index;
use crate::ES;

pub const INDEX: &str = "lighthouse-sites";

// With robots_body stored but not searched.
pub static SITES: Index = Index::new(INDEX, || json!({
    "dynamic": false,
    "properties": {
        "origin": { "type": "keyword" },
        "robots_status": { "type": "keyword" },
        "robots_body": { "type": "text", "index": false },
        "robots_fetched": { "type": "long" },
        "sitemaps_checked": { "type": "long" }
    }
}));

/// The site's document, or None if there isn't one yet.
pub async fn get(origin: &str) -> Result<Option<Value>, String> {
    let response = ES.get(GetParts::IndexId(INDEX, origin)).send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if status.as_u16() == 404 {
        SITES.not_found(response).await;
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
    if !SITES.ready().await? {
        return Ok(());
    }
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
        SITES.not_found(response).await;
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
