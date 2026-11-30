use axum::extract::Query;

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
}

// Open to everyone unless [access] require_signin is on (globals/access.rs).
pub async fn query_list(Query(params): Query<QueryListParams>) -> ApiResult {
    let QueryListParams { query, filter: _ } = params;
    let mut timing_markers = Vec::new();
    timing_markers.push(get_timestamp());

    if is_null_or_whitespace(query.clone()) {
        return Err(ApiError::bad_request("params.query is null or whitespace."));
    }
    
    let query_unwrapped = query.unwrap();

    // Title matches count most, then the text, then the URL; a word that's part of the site's domain matches too,
    // below all of those (see domain_label_queries).
    let mut matches: Vec<Value> = vec![
        // { "wildcard": { "content.title": format!("*{}*", query_unwrapped.clone()) } },
        json!({ "match": { "content.title": { "query": query_unwrapped.clone(), "boost": 3.0 } } }),
        json!({ "match_phrase": { "content.text": { "query": query_unwrapped.clone(), "boost": 2.0 } } }),
        json!({ "match_phrase": { "url": query_unwrapped.clone() } }),
    ];
    matches.extend(domain_label_queries(&query_unwrapped));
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
        "size": 100,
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
    .from(0)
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

// The score a domain match adds. Domain-only matches score a flat 0.5, below any real title or text match.
const DOMAIN_MATCH_BOOST: f64 = 0.5;

// Matches search words against the labels of a page's hostname, so "idunno" finds idunno.org and www.idunno.org (but
// not idunnoX.org). The URL and host are indexed with the standard analyzer, which keeps "idunno.org" as one token,
// so a plain match needs the whole domain; this matches labels in host.keyword (the host as indexed, untokenised)
// instead, so pages already in the index match without being crawled again. Only words that can be hostname labels
// (letters, digits and '-') are used, which also keeps them safe to put in the regular expression.
fn domain_label_queries(query: &str) -> Vec<Value> {
    let mut words: Vec<String> = query
        .split(|c: char| !(c.is_alphanumeric() || c == '-'))
        .map(|word| word.trim_matches('-').to_lowercase())
        .filter(|word| word.len() >= 2 && word.len() <= 63 && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .collect();
    words.dedup();
    words.into_iter().take(8).map(|word| json!({
        "regexp": {
            "host.keyword": {
                "value": format!("(.+\\.)?{word}(\\..+)?"),
                "case_insensitive": true,
                "boost": DOMAIN_MATCH_BOOST
            }
        }
    })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_queries_use_hostname_label_words() {
        let queries = domain_label_queries("Idunno blog, café! a ../evil.*");
        let values: Vec<&str> = queries.iter().map(|q| q["regexp"]["host.keyword"]["value"].as_str().unwrap()).collect();
        assert_eq!(values, vec![r"(.+\.)?idunno(\..+)?", r"(.+\.)?blog(\..+)?", r"(.+\.)?evil(\..+)?"]);
    }
}
