use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::http::header::AUTHORIZATION;

use serde_json::{Value, json};

use diesel::prelude::*;

use crate::global::{ get_timestamp, is_null_or_whitespace };
use crate::responses::*;
use crate::structs::*;
use crate::ES;
use crate::globals::{crawl_queue, crawl_token};

use opensearch::{BulkOperation, BulkParts};
use url::Url;

// Pages from a crawl container. Authenticated by the crawl token its crawler VPS minted for it
// (`Authorization: Crawler <token>`, see globals/crawl_token.rs), which only allows pages from one site.
pub async fn crawler_index(headers: HeaderMap, Json(body): Json<CrawlerIndexBody>) -> ApiResult {
    let token = headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Crawler "))
        .ok_or(ApiError::unauthorized())?;
    let claims = crawl_token::verify(token, &crate::CONFIG_VALUE.crawler, (get_timestamp() / 1000) as i64)
        .map_err(|message| ApiError(StatusCode::UNAUTHORIZED, error_message(&message)))?;

    let mut db = crate::DB_POOL.get()?;

    let actions = body.actions.clone().ok_or(ApiError::bad_request("body.actions is required."))?;

    for data in actions.iter() {
        let url = data.url.as_deref().filter(|url| !is_null_or_whitespace(Some(url.to_string()))).ok_or(ApiError::bad_request("body.actions[].url is required."))?;
        if data.content.is_none() {
            return Err(ApiError::bad_request("body.actions[].content is required."));
        }
        // The token is only good for its own site: a compromised container can't index anyone else's pages.
        if crawl_token::site_of(url).as_deref() != Some(claims.site.as_str()) {
            return Err(ApiError::forbidden(&format!("This crawl token can only index pages on {}.", claims.site)));
        }
        if !crawl_queue::crawl_allowed(url) {
            return Err(ApiError::forbidden(&format!("{} isn't in [crawl] allowed_domains.", claims.site)));
        }
    };

    // The depth links found on these pages are queued with (`lighthouse crawl --depth`, globals/crawl_queue.rs): one
    // less than the job's, or no limit if it has none. None are queued from a page at depth 0, or if the job has been
    // removed from the queue (`lighthouse crawl remove`).
    let job_depth: Option<Option<i32>> = crate::tables::crawler_queue::table
        .filter(crate::tables::crawler_queue::id.eq(claims.job))
        .select(crate::tables::crawler_queue::depth)
        .first(&mut *db)
        .optional()?;
    let link_depth: Option<Option<i32>> = match job_depth {
        Some(None) => Some(None),
        Some(Some(depth)) if depth > 0 => Some(Some(depth - 1)),
        _ => None,
    };

    let mut ops: Vec<BulkOperation<Value>> = Vec::with_capacity(actions.len());

    let mut url_queue: Vec<UrlQueue> = Vec::new();
    let mut seen_links: std::collections::HashSet<String> = std::collections::HashSet::new();

    for data in actions.clone() {
        let url: String = data.url.clone().expect("missing body.url");
        let content: CrawlerIndexBodyActionContent = data.content.clone().expect("missing body.content");

        let created: i64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis().try_into().unwrap();

        let parsed_url = Url::parse(&url).expect("Failed to parse URL");

        for (_, link) in content.urls.clone().unwrap_or(Vec::new()).iter().enumerate() {
            // Only links to sites [crawl] allowed_domains allows are queued.
            if link_depth.is_none() || !crawl_queue::crawl_allowed(link) || !seen_links.insert(link.clone()) {
                continue;
            }
            url_queue.push(UrlQueue {
                url: link.clone(),
                referrer: url.clone(),
            });
        }

        ops.push(
            BulkOperation::delete(url.clone()).into()
        );

        ops.push(
            BulkOperation::create(
                url.clone(),
                json!({
                    "url": url.clone(),
                    "host": parsed_url.host_str(),
                    "content": content,
                    "indexed": created
                })
            ).into()
        );
    };

    // Add bulk event data to elasticsearch.
    ES
    .bulk(BulkParts::Index("lighthouse-index"))
    .body(ops)
    .send()
    .await?;

    // The links that aren't in the queue yet, in batches: a page can have thousands.
    for chunk in url_queue.chunks(500) {
        let existing: std::collections::HashSet<String> = crate::tables::crawler_queue::table
            .filter(crate::tables::crawler_queue::url.eq_any(chunk.iter().map(|x| x.url.as_str())))
            .select(crate::tables::crawler_queue::url)
            .load::<Option<String>>(&mut *db)?
            .into_iter().flatten().collect();
        let created = get_timestamp() as i64;
        let rows: Vec<_> = chunk.iter()
            .filter(|data| !existing.contains(&data.url))
            .map(|data| (
                crate::tables::crawler_queue::url.eq(data.url.as_str()),
                crate::tables::crawler_queue::referrer.eq(data.referrer.as_str()),
                // robots.txt is checked when it's handed to a crawler (globals/crawl_queue.rs).
                crate::tables::crawler_queue::status.eq("pending"),
                crate::tables::crawler_queue::created.eq(created),
                crate::tables::crawler_queue::depth.eq(link_depth.flatten()),
            ))
            .collect();
        if !rows.is_empty() {
            diesel::insert_into(crate::tables::crawler_queue::table).values(&rows).execute(&mut *db)?;
        }
    }

    // The job the token was minted for is done, if it's still this crawler's.
    diesel::update(crate::tables::crawler_queue::table
        .filter(crate::tables::crawler_queue::id.eq(claims.job))
        .filter(crate::tables::crawler_queue::status.eq("crawling"))
        .filter(crate::tables::crawler_queue::crawling_node.eq(&claims.crawler)))
    .set(crate::tables::crawler_queue::status.eq("crawled"))
    .execute(&mut *db)?;

    ok(json!({
        "ok": true
    }))
}

// The next URL to crawl, for a crawler VPS's agent (signed with its [[crawler]] key, keyid "crawler:<id>"). The agent
// then mints a crawl token for it and starts a fresh container.
pub async fn crawler_queue(crawler: CrawlerAuthenticationOutput) -> ApiResult {
    let mut db = crate::DB_POOL.get()?;

    // Atomically claim the next queued URL that robots.txt allows for this crawler (see globals/crawl_queue.rs).
    match crate::globals::crawl_queue::claim_next_url(&mut *db, &crawler.crawler_id).await? {
        Some(item) => ok(json!({
            "ok": true,
            "data": vec![item],
            // [crawl] user_agent, for the crawl container's browser (null: the crawler's default).
            "user_agent": crate::CONFIG_VALUE.crawl.as_ref().and_then(|crawl| crawl.user_agent.clone())
        })),
        None => ok(json!({
            "ok": true,
            "data": Vec::<CrawlerQueue>::new()
        })),
    }
}