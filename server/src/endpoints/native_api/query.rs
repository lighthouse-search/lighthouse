use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use serde::Deserialize;
use serde_json::{Value, json};

use opensearch::SearchParts;

use crate::global::{ get_timestamp, is_null_or_whitespace };
use crate::responses::*;
use crate::structs::*;
use crate::ES;

#[derive(Debug, Default, Deserialize)]
pub struct QueryListParams {
    pub query: Option<String>,
    pub filter: Option<String>,
    // Paging: results from..from+size. Without them, the first 100 (all there was before paging).
    pub from: Option<u32>,
    pub size: Option<u32>,
}

const MAX_PAGE_SIZE: u32 = 100;
// OpenSearch's index.max_result_window: it won't page past this many results.
const MAX_RESULT_WINDOW: u32 = 10_000;

// Open to everyone unless [access] require_signin is on (globals/access.rs).
pub async fn query_list(Query(params): Query<QueryListParams>) -> ApiResult {
    let QueryListParams { query, filter: _, from, size } = params;
    let size = size.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    let from = from.unwrap_or(0).min(MAX_RESULT_WINDOW - size);
    let mut timing_markers = Vec::new();
    timing_markers.push(get_timestamp());

    if is_null_or_whitespace(query.clone()) {
        return Err(ApiError::bad_request("Query is empty"));
    }
    
    let query_unwrapped = query.unwrap();

    // A page on the site the search names comes first (see domain_queries), then title matches, then the text, then
    // the URL.
    let mut matches: Vec<Value> = vec![
        // { "wildcard": { "content.title": format!("*{}*", query_unwrapped.clone()) } },
        json!({ "match": { "content.title": { "query": query_unwrapped.clone(), "boost": 3.0 } } }),
        json!({ "match_phrase": { "content.text": { "query": query_unwrapped.clone(), "boost": 2.0 } } }),
        json!({ "match_phrase": { "url": query_unwrapped.clone() } }),
    ];
    matches.extend(domain_queries(&query_unwrapped));
    let should: Vec<Value> = vec![
        json!({
            "bool": {
                "should": matches,
                "minimum_should_match": 1
            }
        })
    ];

    timing_markers.push(get_timestamp() - timing_markers[0]);

    // json!({
    //     "term": json!({
    //         "url": query_unwrapped.clone(),
    //     })
    // })

    // let mut discussion_output: Option<std::collections::HashMap<String, i64>> = None;
    let _source: Vec<&str> = vec!["host", "url", "content.title", "content.text", "content.urls", "content.metatag", "content.linktag", "indexed"];

    let query: Value = json!({
        "track_total_hits": true,
        "size": size,
        // Best matches first; among equally good ones, the most recently indexed.
        "sort": [
            { "_score": { "order": "desc" } },
            { "indexed": { "order": "desc" } }
        ],
        "query": {
            "bool": {
                "should": should
            }
        },
        "highlight": {
            "fields": {
                "content.text": {
                    // Instead of <em>, see globals/text.rs.
                    "pre_tags": [crate::globals::text::HIGHLIGHT_START.to_string()],
                    "post_tags": [crate::globals::text::HIGHLIGHT_END.to_string()]
                },
            }
        },
        "_source": _source
    });
    // if (aggs.is_none() == false) {
    //     query["aggs"] = aggs.clone().unwrap();
    // }

    timing_markers.push(get_timestamp() - timing_markers[0]);

    let response = ES
    .search(SearchParts::Index(&["lighthouse-index"]))
    .from(from as i64)
    .body(query)
    .send()
    .await?;

    timing_markers.push(get_timestamp() - timing_markers[0]);

    let response_body = response.json::<Value>().await?;
    // println!("response_body {}", response_body.clone());

    if response_body["error"].is_null() == false {
        println!("search backend returned an error: {}", response_body.clone());
        return Err(ApiError::internal("Sorry, something went wrong."));
    }

    timing_markers.push(get_timestamp() - timing_markers[0]);

    let mut results: Vec<SearchResult> = Vec::new();
    if let Some(hits) = response_body["hits"]["hits"].as_array() {
        // println!("HITS: {:?}", hits.clone());
        for hit in hits {
            let response = hit["_source"].clone();
            let mut output: SearchResult = SearchResult {
                url: response["url"].as_str().unwrap().to_string(),
                title: None,
                text: None,
                highlights: Vec::new(),
                favicon: None
            };
            
            if response["content"]["metatag"]["og:title"].is_null() == false  {
                output.title = response["content"]["metatag"]["og:title"].as_str().map(|s| s.to_string());
            } 
            
            // The part of the page that matches the search, with the matches highlighted. If the page's text doesn't
            // match (e.g. only its title or URL did), its description meta tags instead, and without those, the start
            // of its main content (the crawler indexes <main> without navigation and menus, see borderify.js).
            if let Some(fragment) = hit["highlight"]["content.text"][0].as_str() {
                let (text, highlights) = crate::globals::text::highlighted_text(fragment, 100);
                output.text = Some(text);
                output.highlights = highlights;
            } else {
                let metatag = &response["content"]["metatag"];
                let description = metatag["og:description"].as_str().or(metatag["description"].as_str())
                    .filter(|description| !description.trim().is_empty())
                    .or(response["content"]["text"].as_str());
                // Text from the page has line breaks between blocks; a snippet is one line.
                let description = description.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "));
                output.text = crate::globals::text::crop_string(description, 100);
            }

            output.title = crate::globals::text::crop_string(output.title, 100);

            if response["content"]["linktag"]["icon"].is_null() == false {
                if response["content"]["linktag"]["icon"].clone().to_string().starts_with("http") == false && response["content"]["linktag"]["icon"].clone().to_string().starts_with("https://") == false {
                    let favicon_url = format!("https://{}{}", response["host"].as_str().unwrap(), response["content"]["linktag"]["icon"][0].clone().as_str().unwrap());
                    output.favicon = Some(favicon_url)
                } else {
                    output.favicon = response["content"]["linktag"]["icon"].as_str().map(|s| s.to_string());
                }
            }

            results.push(output);
        }
    }

    timing_markers.push(get_timestamp() - timing_markers[0]);
    timing_markers.push(get_timestamp());

    println!("timing_markers: {:?}", timing_markers.clone());

    ok(json!({
        "ok": true,
        "data": results,
        "stats": json!({
            "total": response_body["hits"]["total"]["value"],
            "took": response_body["took"]
        }),
        // "timing": timing_markers[timing_markers.len()-1] - timing_markers[0]
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct QueryProfileParams {
    pub query: Option<String>,
}

// The Wikipedia profile for a search (globals/wikipedia.rs), or null. Separate from query_list so results don't wait on
// Wikipedia; the frontend asks for both at once.
pub async fn query_profile(Query(params): Query<QueryProfileParams>) -> ApiResult {
    if is_null_or_whitespace(params.query.clone()) {
        return Err(ApiError::bad_request("Query is empty"));
    }

    let lookup = crate::globals::wikipedia::profile(params.query.as_deref().unwrap_or_default());
    // No profile is better than holding one up.
    let profile = match tokio::time::timeout(std::time::Duration::from_secs(5), lookup).await {
        Ok(Ok(profile)) => profile,
        Ok(Err(error)) => {
            println!("couldn't look up a profile: {error}");
            None
        }
        Err(_) => {
            println!("looking up a profile timed out");
            None
        }
    };

    ok(json!({
        "ok": true,
        "data": profile
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct QueryProfileImageParams {
    pub url: Option<String>,
}

// A profile's image, proxied from Wikimedia (only from Wikimedia's image hosts, see globals/wikipedia.rs).
pub async fn query_profile_image(Query(params): Query<QueryProfileImageParams>) -> Result<Response, ApiError> {
    use crate::globals::wikipedia::{image, ImageError};

    let Some(url) = params.url.filter(|url| !url.trim().is_empty()) else {
        return Err(ApiError::bad_request("url is empty"));
    };
    let (content_type, bytes) = match image(&url).await {
        Ok(image) => image,
        Err(ImageError::NotAllowed(message)) => return Err(ApiError::bad_request(&message)),
        Err(ImageError::Unreachable(error)) => {
            println!("couldn't proxy a profile image: {error}");
            return Err(ApiError(StatusCode::BAD_GATEWAY, error_message("Couldn't fetch the image.")));
        }
    };

    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, max-age=604800"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox"),
        ],
        bytes,
    ).into_response())
}

// The scores domain matches add. Both are constant (unlike the title and text matches' relevance scores) and higher
// than a title or text match normally scores, so pages on the site being searched for come first; they add to the
// other matches, so among them, ones that also mention the search come first.
const DOMAIN_MATCH_BOOST: f64 = 20.0;
const DOMAIN_LABEL_MATCH_BOOST: f64 = 10.0;

// Matches the search against pages' hostnames:
//   - a search that is a domain ("example.com", or "https://example.com/") matches that site and its subdomains;
//   - each word matches a hostname label before the last one, so "idunno" finds idunno.org and www.idunno.org but
//     not idunnoX.org, and "com" doesn't match every .com site.
// The URL and host are indexed with the standard analyzer, which keeps "idunno.org" as one token, so this uses
// regular expressions on host.keyword (the host as indexed, untokenised), which also works for pages already in the
// index. Only hostname characters (letters, digits, '-' and '.') make it in, which keeps them safe in a regex.
fn domain_queries(query: &str) -> Vec<Value> {
    let regexp = |value: String, boost: f64| json!({
        "regexp": { "host.keyword": { "value": value, "case_insensitive": true, "boost": boost } }
    });
    let is_label = |label: &str| {
        !label.is_empty() && label.len() <= 63 && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !label.starts_with('-') && !label.ends_with('-')
    };

    let mut queries = Vec::new();

    // The whole search as a domain, without a scheme, path or trailing dot.
    let domain = query.trim().to_lowercase();
    let domain = domain.strip_prefix("https://").or(domain.strip_prefix("http://")).unwrap_or(&domain);
    let domain = domain.split(['/', '?', '#']).next().unwrap_or("").trim_end_matches('.');
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() >= 2 && labels.iter().all(|label| is_label(label)) {
        queries.push(regexp(format!("(.+\\.)?{}", labels.join("\\.")), DOMAIN_MATCH_BOOST));
    }

    // Each word as a label (not the last one, which is the TLD).
    let mut words: Vec<String> = query
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .map(|word| word.trim_matches('-').to_lowercase())
        .filter(|word| word.len() >= 2 && is_label(word))
        .collect();
    words.dedup();
    for word in words.into_iter().take(8) {
        queries.push(regexp(format!("(.+\\.)?{word}\\..+"), DOMAIN_LABEL_MATCH_BOOST));
    }
    queries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(query: &str) -> Vec<(String, f64)> {
        domain_queries(query).iter()
            .map(|q| (q["regexp"]["host.keyword"]["value"].as_str().unwrap().to_string(), q["regexp"]["host.keyword"]["boost"].as_f64().unwrap()))
            .collect()
    }

    #[test]
    fn a_domain_search_matches_that_site_first() {
        assert_eq!(values("Example.com"), vec![
            (r"(.+\.)?example\.com".to_string(), DOMAIN_MATCH_BOOST),
            (r"(.+\.)?example\..+".to_string(), DOMAIN_LABEL_MATCH_BOOST),
            (r"(.+\.)?com\..+".to_string(), DOMAIN_LABEL_MATCH_BOOST),
        ]);
        assert_eq!(values("https://example.com/page?x=1")[0].0, r"(.+\.)?example\.com");
    }

    #[test]
    fn words_match_labels_before_the_tld() {
        assert_eq!(values("idunno"), vec![(r"(.+\.)?idunno\..+".to_string(), DOMAIN_LABEL_MATCH_BOOST)]);
        // Nothing that isn't a hostname label gets into a regex.
        let words: Vec<String> = values("blog, café! a ../evil.* x").into_iter().map(|(v, _)| v).collect();
        assert_eq!(words, vec![r"(.+\.)?blog\..+", r"(.+\.)?evil\..+"]);
    }
}
