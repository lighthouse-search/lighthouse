// The profile shown beside search results (an image, a summary and a few facts) when a search names a Wikipedia
// article, e.g. "kendrick lamar". Built from three public APIs, so the frontend never talks to Wikipedia itself:
//
//   1. Wikidata's search finds the item, by its name or any of its other names ("lalisa manobal" and "lisa" both find
//      Lisa, "k.dot" Kendrick Lamar), and its English Wikipedia article. Only the top result counts, and only if the
//      name it matched is the search, ignoring case and punctuation, so "rust async error" doesn't get a profile. If
//      Wikidata has nothing, Wikipedia's search is tried the same way, against article titles (ignoring a
//      "(disambiguator)") and redirects.
//   2. Wikipedia's REST summary gives the title, description, first paragraph, image and Wikidata item.
//   3. Only people, performing groups (bands, duos, comedy troupes, ...) and sports teams get a profile, not
//      companies, places or products ("discord" doesn't). Wikidata says what the item is an instance of (P31): a
//      human (Q5) counts, and otherwise the Wikidata Query Service says whether any of those classes is a kind of
//      one of GROUP_CLASSES.
//   4. Wikidata gives the facts (born, occupations, founded, ...), and a second call the labels of the items they name.
//
// Searches are sent to Wikipedia, so an instance can turn this off:
//
//   [profiles]
//   wikipedia = false
//   cache_hours = 168
//   user_agent = "LighthouseBot/1.0 (+https://lighthouse.example.com/bot; admin@example.com)"
//
// Wikimedia throttles user agents without contact details hard (a bare "LighthouseBot/1.0" gets 429s), so requests
// to it use user_agent, else [crawl] user_agent if that has a URL or email in it, else DEFAULT_USER_AGENT.
//
// Profiles (and searches without one) are cached in OpenSearch (the `lighthouse-profiles` index, one document per
// normalised search) for cache_hours, default a week, so they survive restarts and are shared by every Lighthouse
// server. Wikipedia is asked again once one expires. They aren't kept in memory, so clearing them (`lighthouse profiles
// clear`) takes effect straight away.
//
// Profile images are proxied through Lighthouse (image() below, /query/profile/image), so viewers' browsers don't
// contact Wikimedia either. Only images on Wikimedia's image hosts are fetched, so it can't proxy anything else.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use once_cell::sync::Lazy;
use opensearch::indices::{IndicesCreateParts, IndicesExistsParts};
use opensearch::{DeleteByQueryParts, DeleteParts, GetParts, IndexParts};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use crate::global::now_ms;
use crate::{CONFIG_VALUE, ES};

pub const INDEX: &str = "lighthouse-profiles";
const DEFAULT_CACHE_HOURS: u64 = 168;
// Stored with each cached profile; ones stored with another version are looked up again. Bump it when what a
// profile is (or who gets one) changes.
const CACHE_VERSION: i64 = 5;
// Longer than any article title someone would search for.
const MAX_QUERY_LEN: usize = 100;
const MAX_VALUES_PER_FACT: usize = 5;
const MAX_EXTRACT_SENTENCES: usize = 2;
const MAX_EXTRACT_LEN: usize = 600;
// Where Wikipedia's summaries point images. Exact hosts, not *.wikimedia.org, which also has wikis serving HTML.
const IMAGE_HOSTS: [&str; 2] = ["upload.wikimedia.org", "thumb.wikimedia.org"];
// Raster images only: an SVG can carry scripts, which would run on Lighthouse's origin if the proxy URL were opened.
const IMAGE_TYPES: [&str; 5] = ["image/jpeg", "image/png", "image/gif", "image/webp", "image/avif"];
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const API_HOSTS: [&str; 3] = ["en.wikipedia.org", "www.wikidata.org", "query.wikidata.org"];
const HUMAN: &str = "Q5";
// Performing arts group (girl group, musical duo, comedy troupe, ... are subclasses), sports team (basketball team,
// national football team, ...) and sports club (association football club, ...: Manchester United is a club, not a
// team). Not sports organization, which also has leagues and governing bodies.
const GROUP_CLASSES: [&str; 3] = ["Q105815710", "Q12973014", "Q847017"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub title: String,
    pub description: Option<String>,
    // The start of the article's first paragraph (up to three sentences), as plain text.
    pub extract: Option<String>,
    pub image: Option<String>,
    // The Wikipedia article (the text is CC BY-SA, so it's credited and linked).
    pub url: String,
    pub facts: Vec<ProfileFact>,
    // When they were born and died, ms since the epoch (midnight UTC), if Wikidata has the day.
    #[serde(default)]
    pub born: Option<i64>,
    #[serde(default)]
    pub died: Option<i64>,
    // Whether they've died: Wikidata can say someone died without the day (or at all), so this isn't died.is_some().
    #[serde(default)]
    pub dead: bool,
}

impl Profile {
    /// "age 96" if they're alive (at `today`), "aged 96" (at their death) if not. None without the days to work it out
    /// from.
    fn age(&self, today: Date) -> Option<String> {
        let born = Date::from_timestamp(self.born?);
        if self.dead {
            let (years, _) = age(born, Date::from_timestamp(self.died?))?;
            Some(format!("aged {years}"))
        } else {
            let (years, _) = age(born, today)?;
            // Older than anyone alive: Wikidata just doesn't say when they died.
            (years <= MAX_LIVING_AGE).then(|| format!("age {years}"))
        }
    }

    /// With their age on their death date if they've died, otherwise on their birth date. Ages change, so they're
    /// added to profiles as they're served rather than cached with them.
    fn with_age(mut self, today: Date) -> Profile {
        if let Some(age) = self.age(today) {
            let label = if self.dead { DIED_LABEL } else { BORN_LABEL };
            if let Some(fact) = self.facts.iter_mut().find(|fact| fact.label == label) {
                fact.value.push_str(&format!(" ({age})"));
            }
        }
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileFact {
    pub label: String,
    pub value: String,
}

// Wikidata properties shown as facts, in this order, when the item has them.
enum Fact {
    // A date, then a place: "June 17, 1987, Compton".
    DateAndPlace(&'static str, &'static str, &'static str),
    // Every value of these properties (items, strings or monolingual text), joined.
    Values(&'static str, &'static [&'static str], &'static str),
}

const BORN: &str = "P569";
const DIED: &str = "P570";
const BORN_LABEL: &str = "Born";
const DIED_LABEL: &str = "Died";

const FACTS: &[Fact] = &[
    Fact::DateAndPlace(BORN_LABEL, BORN, "P19"),
    Fact::DateAndPlace(DIED_LABEL, DIED, "P20"),
    Fact::Values("Birth name", &["P1477"], ", "),
    Fact::Values("Other names", &["P742", "P1449"], " • "),
    Fact::Values("Occupations", &["P106"], ", "),
    Fact::DateAndPlace("Founded", "P571", "P740"),
    Fact::Values("Founders", &["P112"], ", "),
];

pub fn enabled() -> bool {
    CONFIG_VALUE.profiles.as_ref().map(|profiles| profiles.wikipedia).unwrap_or(true)
}

fn cache_for() -> Duration {
    let hours = CONFIG_VALUE.profiles.as_ref().and_then(|profiles| profiles.cache_hours).unwrap_or(DEFAULT_CACHE_HOURS);
    Duration::from_secs(hours * 60 * 60)
}

/// The profile for a search, or None when it doesn't name an article (or profiles are off): from OpenSearch if it's
/// younger than cache_hours, else from Wikipedia (and saved there). Errors are Wikipedia or Wikidata being
/// unreachable, and aren't cached.
pub async fn profile(query: &str) -> Result<Option<Profile>, String> {
    let key = normalise(query);
    if !enabled() || key.is_empty() || query.chars().count() > MAX_QUERY_LEN {
        return Ok(None);
    }

    let with_age = |profile: Option<Profile>| profile.map(|profile| profile.with_age(Date::today()));

    let cache_for = cache_for();
    match stored(&key).await {
        Ok(Some((fetched, profile))) => {
            let age = Duration::from_millis((now_ms() - fetched).max(0) as u64);
            if age < cache_for {
                return Ok(with_age(profile));
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("profile cache: {e}"),
    }

    let profile = fetch(query, &key).await?;
    if let Err(e) = store(&key, &profile).await {
        log::warn!("profile cache: {e}");
    }
    Ok(with_age(profile))
}

// --- the OpenSearch cache -------------------------------------------------

static INDEX_READY: AtomicBool = AtomicBool::new(false);

// Creates the index (with the profile stored but not searched) if it isn't there.
async fn ensure_index() -> Result<(), String> {
    if INDEX_READY.load(Ordering::Relaxed) {
        return Ok(());
    }
    let exists = ES.indices().exists(IndicesExistsParts::Index(&[INDEX])).send().await.map_err(|e| e.to_string())?;
    if !exists.status_code().is_success() {
        let response = ES.indices().create(IndicesCreateParts::Index(INDEX))
            .body(json!({
                "mappings": {
                    "dynamic": false,
                    "properties": {
                        "query": { "type": "keyword" },
                        "profile": { "type": "object", "enabled": false },
                        "fetched": { "type": "long" }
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

// When the search's profile was fetched (ms since the epoch) and the profile (None for no article), if it's stored.
async fn stored(key: &str) -> Result<Option<(i64, Option<Profile>)>, String> {
    let response = ES.get(GetParts::IndexId(INDEX, key)).send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if status.as_u16() == 404 {
        return Ok(None);
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't read {key:?} from {INDEX} ({status}): {body}"));
    }
    let Some(fetched) = body["_source"]["fetched"].as_i64() else { return Ok(None) };
    if body["_source"]["version"].as_i64() != Some(CACHE_VERSION) {
        return Ok(None);
    }
    // One that doesn't parse (an older shape) is as good as not stored.
    match serde_json::from_value::<Option<Profile>>(body["_source"]["profile"].clone()) {
        Ok(profile) => Ok(Some((fetched, profile))),
        Err(_) => Ok(None),
    }
}

async fn store(key: &str, profile: &Option<Profile>) -> Result<(), String> {
    ensure_index().await?;
    let response = ES.index(IndexParts::IndexId(INDEX, key))
        .body(json!({ "query": key, "profile": profile, "fetched": now_ms(), "version": CACHE_VERSION }))
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("couldn't save {key:?} to {INDEX} ({status}): {body}"));
    }
    Ok(())
}

/// Drops the search's cached profile, so it's looked up on Wikipedia again. Whether there was one.
pub async fn forget(query: &str) -> Result<bool, String> {
    let key = normalise(query);
    if key.is_empty() {
        return Ok(false);
    }
    let response = ES.delete(DeleteParts::IndexId(INDEX, &key)).send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if status.as_u16() == 404 {
        return Ok(false);
    }
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("couldn't delete {key:?} from {INDEX} ({status}): {body}"));
    }
    Ok(true)
}

/// Drops every cached profile. How many there were.
pub async fn forget_all() -> Result<u64, String> {
    let response = ES.delete_by_query(DeleteByQueryParts::Index(&[INDEX]))
        .body(json!({ "query": { "match_all": {} } }))
        .refresh(true)
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    // No index: nothing's been cached yet.
    if status.as_u16() == 404 {
        return Ok(0);
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't clear {INDEX} ({status}): {body}"));
    }
    Ok(body["deleted"].as_u64().unwrap_or(0))
}

// --- images ---------------------------------------------------------------

/// Whether the image proxy may fetch `url`: https on one of IMAGE_HOSTS, on the default port, without credentials.
pub fn image_url_allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.host(), Some(url::Host::Domain(host)) if IMAGE_HOSTS.contains(&host))
}

// See the top of this file.
const DEFAULT_USER_AGENT: &str = "LighthouseBot/1.0 (+https://github.com/lighthouse-search/lighthouse)";

fn user_agent() -> String {
    let usable = |ua: &str| !ua.trim().is_empty() && !ua.chars().any(char::is_control);
    if let Some(ua) = CONFIG_VALUE.profiles.as_ref().and_then(|profiles| profiles.user_agent.as_deref()).filter(|ua| usable(ua)) {
        return ua.trim().to_string();
    }
    let crawl = crate::globals::robots::user_agent();
    if crawl.contains("http") || crawl.contains('@') {
        crawl
    } else {
        DEFAULT_USER_AGENT.to_string()
    }
}

// For Wikipedia's and Wikidata's APIs. Redirects (a summary for a redirect's title) stay on those hosts.
static API_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(user_agent())
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let host = attempt.url().host_str().unwrap_or("");
            if attempt.previous().len() >= 3 {
                attempt.error("too many redirects")
            } else if attempt.url().scheme() != "https" || !API_HOSTS.contains(&host) {
                attempt.error("redirected off Wikipedia and Wikidata")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .expect("Failed to build the Wikipedia HTTP client")
});

// Its own client so redirects are held to IMAGE_HOSTS too.
static IMAGE_CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(user_agent())
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 3 {
                attempt.error("too many redirects")
            } else if !image_url_allowed(attempt.url()) {
                attempt.error("redirected off Wikimedia's image hosts")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .expect("Failed to build the profile image HTTP client")
});

pub enum ImageError {
    // Not a Wikimedia image URL (or not an image, or too big).
    NotAllowed(String),
    Unreachable(String),
}

/// A profile image from Wikimedia: its content type and bytes.
pub async fn image(url: &str) -> Result<(&'static str, Vec<u8>), ImageError> {
    let parsed = Url::parse(url).map_err(|_| ImageError::NotAllowed("That isn't a URL.".to_string()))?;
    if !image_url_allowed(&parsed) {
        return Err(ImageError::NotAllowed("Only images on Wikimedia can be fetched.".to_string()));
    }

    let mut response = IMAGE_CLIENT.get(parsed).send().await
        .map_err(|e| ImageError::Unreachable(format!("couldn't fetch {url}: {e:#}")))?;
    if !response.status().is_success() {
        return Err(ImageError::Unreachable(format!("{url} returned {}", response.status())));
    }

    let content_type = response.headers().get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase())
        .and_then(|value| IMAGE_TYPES.iter().find(|allowed| **allowed == value).copied())
        .ok_or_else(|| ImageError::NotAllowed("That isn't an image.".to_string()))?;
    if response.content_length().is_some_and(|length| length as usize > MAX_IMAGE_BYTES) {
        return Err(ImageError::NotAllowed("That image is too big.".to_string()));
    }

    // Read in chunks, so a response without (or lying about) its length is still capped.
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| ImageError::Unreachable(format!("couldn't read {url}: {e}")))? {
        if bytes.len() + chunk.len() > MAX_IMAGE_BYTES {
            return Err(ImageError::NotAllowed("That image is too big.".to_string()));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((content_type, bytes))
}

// --- looking it up --------------------------------------------------------

async fn fetch(query: &str, key: &str) -> Result<Option<Profile>, String> {
    let Some(title) = find_article(query, key).await? else { return Ok(None) };

    let mut summary_url = Url::parse("https://en.wikipedia.org/api/rest_v1/page/summary/").unwrap();
    summary_url.path_segments_mut().unwrap().pop_if_empty().push(&title.replace(' ', "_"));
    let summary = get_json(summary_url).await?;

    // A disambiguation page ("Mercury") isn't about one thing.
    if summary["type"].as_str() != Some("standard") {
        return Ok(None);
    }
    // "Lisa (rapper)" is shown as "Lisa".
    let Some(title) = summary["title"].as_str().map(without_disambiguator) else { return Ok(None) };
    let Some(url) = summary["content_urls"]["desktop"]["page"].as_str() else { return Ok(None) };

    // Without a Wikidata item, there's no telling what it is.
    let Some(item) = summary["wikibase_item"].as_str() else { return Ok(None) };
    let entity = wikidata(&[item], "claims").await?;
    let claims = &entity[item]["claims"];
    if !is_person_or_group(claims).await? {
        return Ok(None);
    }
    let life = Life::of(claims);
    let facts = facts(claims, title).await?;

    Ok(Some(Profile {
        title: title.to_string(),
        description: non_empty(&summary["description"]),
        extract: crate::globals::text::crop_string(
            non_empty(&summary["extract"]).map(|extract| first_sentences(&extract, MAX_EXTRACT_SENTENCES)),
            MAX_EXTRACT_LEN,
        ),
        image: non_empty(&summary["thumbnail"]["source"]),
        url: url.to_string(),
        facts,
        born: life.born.and_then(Date::timestamp),
        died: life.died.and_then(Date::timestamp),
        dead: life.dead,
    }))
}

// The title of the English Wikipedia article the search names, from Wikidata, else Wikipedia.
async fn find_article(query: &str, key: &str) -> Result<Option<String>, String> {
    match find_on_wikidata(query, key).await? {
        Some(title) => Ok(Some(title)),
        None => find_on_wikipedia(query, key).await,
    }
}

// The article for the top Wikidata item, if the name it matched (its label or an alias) is the search.
async fn find_on_wikidata(query: &str, key: &str) -> Result<Option<String>, String> {
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbsearchentities"), ("search", query), ("language", "en"), ("uselang", "en"), ("type", "item"),
        ("limit", "1"), ("format", "json"),
    ]).unwrap();
    let response = get_json(url).await?;

    let Some(top) = response["search"].get(0) else { return Ok(None) };
    let (Some(item), Some(matched)) = (top["id"].as_str(), top["match"]["text"].as_str()) else { return Ok(None) };
    if normalise(matched) != key {
        return Ok(None);
    }

    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbgetentities"), ("ids", item), ("props", "sitelinks"), ("sitefilter", "enwiki"),
        ("format", "json"),
    ]).unwrap();
    Ok(non_empty(&get_json(url).await?["entities"][item]["sitelinks"]["enwiki"]["title"]))
}

// The article the top Wikipedia search result is, if its title (or the redirect it was found by) is the search.
async fn find_on_wikipedia(query: &str, key: &str) -> Result<Option<String>, String> {
    let url = Url::parse_with_params("https://en.wikipedia.org/w/api.php", &[
        ("action", "query"), ("list", "search"), ("srsearch", query), ("srlimit", "1"), ("srprop", "redirecttitle"),
        ("format", "json"), ("formatversion", "2"),
    ]).unwrap();
    let response = get_json(url).await?;

    let Some(top) = response["query"]["search"].get(0) else { return Ok(None) };
    let Some(title) = top["title"].as_str() else { return Ok(None) };
    let names_it = |name: &str| normalise(without_disambiguator(name)) == key;
    if names_it(title) || top["redirecttitle"].as_str().is_some_and(names_it) {
        Ok(Some(title.to_string()))
    } else {
        Ok(None)
    }
}

// Whether the item is a human, or an instance of a kind of one of GROUP_CLASSES.
async fn is_person_or_group(claims: &Value) -> Result<bool, String> {
    // Every statement, whatever its rank: a band is still a band if one of its classes is deprecated.
    let classes: Vec<&str> = claims["P31"].as_array().into_iter().flatten()
        .filter_map(|statement| statement["mainsnak"]["datavalue"]["value"]["id"].as_str())
        .collect();
    if classes.contains(&HUMAN) {
        return Ok(true);
    }
    // Ids go into the query, so only well-formed ones ("Q" and digits).
    let classes: Vec<String> = classes.into_iter()
        .filter(|id| id.len() > 1 && id.starts_with('Q') && id[1..].chars().all(|c| c.is_ascii_digit()))
        .map(|id| format!("wd:{id}"))
        .collect();
    if classes.is_empty() {
        return Ok(false);
    }
    let roots: Vec<String> = GROUP_CLASSES.iter().map(|id| format!("wd:{id}")).collect();
    let sparql = format!(
        "ASK {{ VALUES ?class {{ {} }} VALUES ?root {{ {} }} ?class wdt:P279* ?root . }}",
        classes.join(" "),
        roots.join(" ")
    );
    let url = Url::parse_with_params("https://query.wikidata.org/sparql", &[("query", sparql.as_str()), ("format", "json")]).unwrap();
    get_json(url).await?["boolean"].as_bool().ok_or_else(|| "the Wikidata Query Service didn't answer".to_string())
}

async fn facts(claims: &Value, title: &str) -> Result<Vec<ProfileFact>, String> {
    // The items the facts name (places, occupations, ...), labelled in one more call.
    let mut ids: Vec<String> = Vec::new();
    for fact in FACTS {
        let properties: Vec<&str> = match fact {
            Fact::DateAndPlace(_, _, place) => vec![place],
            Fact::Values(_, properties, _) => properties.to_vec(),
        };
        for property in properties {
            for value in values(claims, property).into_iter().take(MAX_VALUES_PER_FACT) {
                if let Some(id) = value["id"].as_str() {
                    if !ids.iter().any(|known| known == id) {
                        ids.push(id.to_string());
                    }
                }
            }
        }
    }
    // wbgetentities takes up to 50 ids.
    ids.truncate(50);
    let labels = if ids.is_empty() {
        Value::Null
    } else {
        wikidata(&ids.iter().map(String::as_str).collect::<Vec<_>>(), "labels").await?
    };
    let label = |value: &Value| -> Option<String> {
        if let Some(id) = value["id"].as_str() {
            return non_empty(&labels[id]["labels"]["en"]["value"]);
        }
        // Strings, or monolingual text.
        non_empty(value).or_else(|| non_empty(&value["text"]))
    };

    let mut facts = Vec::new();
    for fact in FACTS {
        let (label_text, value) = match fact {
            Fact::DateAndPlace(label_text, date, place) => {
                let date = values(claims, date).first().and_then(|value| Date::parse(value));
                let place = values(claims, place).first().and_then(|value| label(value));
                let parts: Vec<String> = [date.map(Date::format), place].into_iter().flatten().collect();
                (*label_text, parts.join(", "))
            }
            Fact::Values(label_text, properties, separator) => {
                let mut parts: Vec<String> = Vec::new();
                for property in properties.iter() {
                    for value in values(claims, property) {
                        if let Some(text) = label(value) {
                            if !parts.contains(&text) && parts.len() < MAX_VALUES_PER_FACT {
                                parts.push(text);
                            }
                        }
                    }
                }
                // Most people's birth name is their article's title.
                if *label_text == "Birth name" && parts.iter().any(|name| name == title) {
                    continue;
                }
                (*label_text, parts.join(separator))
            }
        };
        if !value.is_empty() {
            facts.push(ProfileFact { label: label_text.to_string(), value });
        }
    }
    Ok(facts)
}

// A property's values: the preferred ones if any are, otherwise the normal ones (never deprecated ones).
fn values<'a>(claims: &'a Value, property: &str) -> Vec<&'a Value> {
    let Some(statements) = claims[property].as_array() else { return Vec::new() };
    let with_rank = |rank: &str| -> Vec<&'a Value> {
        statements.iter()
            .filter(|statement| statement["rank"].as_str() == Some(rank))
            .filter_map(|statement| statement["mainsnak"]["datavalue"].get("value"))
            .collect()
    };
    let preferred = with_rank("preferred");
    if preferred.is_empty() { with_rank("normal") } else { preferred }
}

async fn wikidata(ids: &[&str], props: &str) -> Result<Value, String> {
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbgetentities"), ("ids", &ids.join("|")), ("props", props), ("languages", "en"),
        ("format", "json"),
    ]).unwrap();
    Ok(get_json(url).await?["entities"].take())
}

async fn get_json(url: Url) -> Result<Value, String> {
    let response = API_CLIENT.get(url.clone()).send().await.map_err(|e| format!("couldn't fetch {url}: {e:#}"))?;
    if !response.status().is_success() {
        return Err(format!("{url} returned {}", response.status()));
    }
    response.json::<Value>().await.map_err(|e| format!("{url} didn't return JSON: {e}"))
}

// --- dates ----------------------------------------------------------------

// Nobody alive is older; an older "living" person is one Wikidata has no death date for.
const MAX_LIVING_AGE: i64 = 130;
const MS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

// A date as precisely as Wikidata knows it. Years are astronomical (1 BC is 0, 44 BC is -43), so they subtract.
// Dates before 1582 may be Julian-calendar ones (Wikidata's calendarmodel); they're treated as Gregorian, which can
// put a timestamp days out but doesn't change an age.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Date {
    year: i64,
    month: Option<u32>,
    day: Option<u32>,
}

impl Date {
    /// A Wikidata time value, {"time": "+1930-08-30T00:00:00Z", "precision": 11}, at its precision: 11 (or finer) is a
    /// day, 10 a month, 9 a year. Coarser ones (decades, centuries) are None. Wikidata's BC years skip year 0: "-0044"
    /// is 44 BC.
    fn parse(value: &Value) -> Option<Date> {
        let time = value["time"].as_str()?;
        let precision = value["precision"].as_u64()?;
        let (bc, rest) = match time.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, time.strip_prefix('+').unwrap_or(time)),
        };
        let mut parts = rest.split(['-', 'T']);
        let year: i64 = parts.next()?.parse().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        if year == 0 {
            return None;
        }
        let year = if bc { 1 - year } else { year };

        let date = match precision {
            9 => Date { year, month: None, day: None },
            10 => Date { year, month: Some(month), day: None },
            11.. => Date { year, month: Some(month), day: Some(day) },
            _ => return None,
        };
        let month_ok = date.month.is_none_or(|month| (1..=12).contains(&month));
        let day_ok = date.day.is_none_or(|day| day >= 1 && day <= days_in_month(year, month));
        (month_ok && day_ok).then_some(date)
    }

    /// Today, in UTC.
    fn today() -> Date {
        Date::from_timestamp(now_ms())
    }

    /// The day (in UTC) a timestamp in ms since the epoch is on.
    fn from_timestamp(ms: i64) -> Date {
        Date::from_days(ms.div_euclid(MS_PER_DAY))
    }

    /// Midnight UTC at the start of the day, in ms since the epoch. None unless the day is known.
    fn timestamp(self) -> Option<i64> {
        Some(self.days()? * MS_PER_DAY)
    }

    // Days since 1970-01-01 (negative before), for a date with its day. Howard Hinnant's days_from_civil.
    fn days(self) -> Option<i64> {
        let (month, day) = (self.month? as i64, self.day? as i64);
        let year = if month <= 2 { self.year - 1 } else { self.year };
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Some(era * 146097 + day_of_era - 719468)
    }

    // The inverse of days(): civil_from_days.
    fn from_days(days: i64) -> Date {
        let days = days + 719468;
        let era = days.div_euclid(146097);
        let day_of_era = days - era * 146097;
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
        let year = year_of_era + era * 400 + if month <= 2 { 1 } else { 0 };
        Date { year, month: Some(month as u32), day: Some(day as u32) }
    }

    /// "August 30, 1930", "August 1930", "1930" or "44 BC".
    fn format(self) -> String {
        const MONTHS: [&str; 12] = [
            "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
            "November", "December",
        ];
        let year = if self.year <= 0 { format!("{} BC", 1 - self.year) } else { self.year.to_string() };
        match (self.month, self.day) {
            (Some(month), Some(day)) => format!("{} {day}, {year}", MONTHS[month as usize - 1]),
            (Some(month), None) => format!("{} {year}", MONTHS[month as usize - 1]),
            _ => year,
        }
    }
}

fn days_in_month(year: i64, month: u32) -> u32 {
    let leap = year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Whole years from `birth` to `at`, as (youngest, oldest) they could be: the same unless the dates are too imprecise
/// to say whether the birthday had come ("aged 95–96"). None if `at` is before `birth`.
fn age(birth: Date, at: Date) -> Option<(i64, i64)> {
    let years = at.year - birth.year;
    let had_birthday = match (birth.month, at.month, birth.day, at.day) {
        (Some(born), Some(now), _, _) if born != now => Some(now > born),
        (Some(_), Some(_), Some(born), Some(now)) => Some(now >= born),
        _ => None,
    };
    let (youngest, oldest) = match had_birthday {
        Some(true) => (years, years),
        Some(false) => (years - 1, years - 1),
        None => (years - 1, years),
    };
    (oldest >= 0).then_some((youngest.max(0), oldest))
}

// Someone's birth and death, from their Wikidata claims.
struct Life {
    born: Option<Date>,
    died: Option<Date>,
    // Wikidata can say someone died without saying when (an "unknown value" date of death).
    dead: bool,
}

impl Life {
    fn of(claims: &Value) -> Life {
        let date = |property: &str| values(claims, property).first().and_then(|value| Date::parse(value));
        Life {
            born: date(BORN),
            died: date(DIED),
            dead: claims[DIED].as_array().is_some_and(|statements| !statements.is_empty()),
        }
    }

}

// Lowercase letters and digits, words separated by one space: "Kendrick  Lamar!" -> "kendrick lamar".
fn normalise(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

// "Mercury (planet)" -> "Mercury".
fn without_disambiguator(title: &str) -> &str {
    match title.rfind(" (") {
        Some(index) if title.ends_with(')') => &title[..index],
        _ => title,
    }
}

// The first `count` sentences of `text`. A sentence ends at '.', '!' or '?' followed by a space and a capital letter
// (or digit or quote), except after an initial ("J. R. R. Tolkien"), a title ("Dr. Smith") or an abbreviation with
// dots in it ("the U.S. Army").
fn first_sentences(text: &str, count: usize) -> String {
    const TITLES: [&str; 8] = ["Mr", "Mrs", "Ms", "Dr", "St", "Jr", "Sr", "Mt"];
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut found = 0;
    for (i, &(index, c)) in chars.iter().enumerate() {
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let next = chars.get(i + 1).map(|&(_, c)| c);
        let after = chars.get(i + 2).map(|&(_, c)| c);
        let starts_sentence = after.is_some_and(|c| c.is_uppercase() || c.is_ascii_digit() || c == '"' || c == '“');
        if next != Some(' ') || !starts_sentence {
            continue;
        }
        let word = text[..index].rsplit(' ').next().unwrap_or("");
        let initial = word.chars().count() == 1 && word.chars().all(char::is_uppercase);
        if c == '.' && (initial || TITLES.contains(&word) || word.contains('.')) {
            continue;
        }
        found += 1;
        if found == count {
            return text[..index + c.len_utf8()].to_string();
        }
    }
    text.to_string()
}

fn non_empty(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_wikimedia_images_are_proxied() {
        let allowed = |url: &str| image_url_allowed(&Url::parse(url).unwrap());
        assert!(allowed("https://upload.wikimedia.org/wikipedia/commons/thumb/1/18/a.jpg/330px-a.jpg"));
        assert!(allowed("https://thumb.wikimedia.org/wikipedia/commons/thumb/1/18/a.jpg/330px-a.jpg?utm_source=x"));
        assert!(allowed("https://UPLOAD.wikimedia.org/a.jpg"));
        for url in [
            "http://upload.wikimedia.org/a.jpg",
            "https://upload.wikimedia.org:8443/a.jpg",
            "https://user:pass@upload.wikimedia.org/a.jpg",
            "https://upload.wikimedia.org@evil.example/a.jpg",
            "https://upload.wikimedia.org.evil.example/a.jpg",
            "https://evilupload.wikimedia.org/a.jpg",
            "https://evilwikimedia.org/a.jpg",
            "https://commons.wikimedia.org/wiki/File:a.jpg",
            "https://en.wikipedia.org/a.jpg",
            "https://127.0.0.1/a.jpg",
            "file:///etc/passwd",
        ] {
            assert!(!allowed(url), "{url}");
        }
    }

    #[test]
    fn titles_match_searches_loosely() {
        assert_eq!(normalise("Kendrick  Lamar!"), "kendrick lamar");
        assert_eq!(normalise(without_disambiguator("Mercury (planet)")), "mercury");
        assert_eq!(without_disambiguator("Rust"), "Rust");
    }

    #[test]
    fn the_first_sentences() {
        let text = "One. Two! Three? Four.";
        assert_eq!(first_sentences(text, 3), "One. Two! Three?");
        assert_eq!(first_sentences(text, 10), text);
        assert_eq!(first_sentences("J. R. R. Tolkien was a writer. He was born in 1892. Next. More.", 2),
            "J. R. R. Tolkien was a writer. He was born in 1892.");
        assert_eq!(first_sentences("He served in the U.S. Army. Dr. Smith said so. Then. More.", 2),
            "He served in the U.S. Army. Dr. Smith said so.");
        assert_eq!(first_sentences("It costs 1.5 dollars. A lot.", 1), "It costs 1.5 dollars.");
    }

    fn date(time: &str, precision: u64) -> Option<Date> {
        Date::parse(&json!({ "time": time, "precision": precision }))
    }

    fn day(year: i64, month: u32, day: u32) -> Date {
        Date { year, month: Some(month), day: Some(day) }
    }

    #[test]
    fn dates_at_their_precision() {
        let formatted = |time: &str, precision: u64| date(time, precision).map(Date::format);
        assert_eq!(formatted("+1930-08-30T00:00:00Z", 11).as_deref(), Some("August 30, 1930"));
        assert_eq!(formatted("+1976-04-00T00:00:00Z", 10).as_deref(), Some("April 1976"));
        assert_eq!(formatted("+1976-00-00T00:00:00Z", 9).as_deref(), Some("1976"));
        assert_eq!(formatted("-0044-03-15T00:00:00Z", 11).as_deref(), Some("March 15, 44 BC"));
        assert_eq!(formatted("+1900-00-00T00:00:00Z", 7), None);
        assert_eq!(formatted("+1999-02-29T00:00:00Z", 11), None);
        assert_eq!(formatted("+2000-02-29T00:00:00Z", 11).as_deref(), Some("February 29, 2000"));
    }

    #[test]
    fn dates_to_timestamps() {
        assert_eq!(date("+1930-08-30T00:00:00Z", 11).and_then(Date::timestamp), Some(-1241481600000));
        assert_eq!(date("+2026-12-01T00:00:00Z", 11).and_then(Date::timestamp), Some(1796083200000));
        assert_eq!(date("+2000-02-29T00:00:00Z", 11).and_then(Date::timestamp), Some(951782400000));
        assert_eq!(date("+1970-01-01T00:00:00Z", 11).and_then(Date::timestamp), Some(0));
        // Only days have one.
        assert_eq!(date("+1930-08-00T00:00:00Z", 10).and_then(Date::timestamp), None);
        for days in [-1_000_000, -719468, -1, 0, 1, 11016, 20788, 1_000_000] {
            assert_eq!(Date::from_days(days).days(), Some(days));
        }
    }

    #[test]
    fn ages() {
        let buffett = day(1930, 8, 30);
        assert_eq!(age(buffett, day(2026, 12, 1)), Some((96, 96)));
        assert_eq!(age(buffett, day(2026, 8, 29)), Some((95, 95)));
        assert_eq!(age(buffett, day(2026, 8, 30)), Some((96, 96)));
        // Only the year: they may or may not have had their birthday.
        assert_eq!(age(Date { year: 1930, month: None, day: None }, day(2026, 12, 1)), Some((95, 96)));
        // Julius Caesar, across BC years.
        assert_eq!(age(date("-0100-07-12T00:00:00Z", 11).unwrap(), date("-0044-03-15T00:00:00Z", 11).unwrap()), Some((55, 55)));
        assert_eq!(age(day(2020, 1, 1), day(2019, 1, 1)), None);
    }

    #[test]
    fn age_goes_with_life_or_death() {
        let ms = |date: Date| date.timestamp();
        let profile = |born: Option<i64>, died: Option<i64>, dead: bool| Profile {
            title: "Warren Buffett".to_string(),
            description: None,
            extract: None,
            image: None,
            url: String::new(),
            facts: vec![
                ProfileFact { label: BORN_LABEL.to_string(), value: "August 30, 1930, Omaha".to_string() },
                ProfileFact { label: DIED_LABEL.to_string(), value: "December 1, 2026, Omaha".to_string() },
            ],
            born,
            died,
            dead,
        };
        let facts = |profile: Profile| profile.with_age(day(2026, 12, 3)).facts.into_iter().map(|fact| fact.value).collect::<Vec<_>>();
        let born = ms(day(1930, 8, 30));

        assert_eq!(facts(profile(born, None, false)), ["August 30, 1930, Omaha (age 96)", "December 1, 2026, Omaha"]);
        assert_eq!(facts(profile(born, ms(day(2026, 12, 1)), true)), ["August 30, 1930, Omaha", "December 1, 2026, Omaha (aged 96)"]);
        // Died, but not on a known day: no age, rather than one as if they were alive.
        assert_eq!(facts(profile(born, None, true)), ["August 30, 1930, Omaha", "December 1, 2026, Omaha"]);
        // Born in 1700 with no death date isn't alive at 326.
        assert_eq!(profile(ms(day(1700, 1, 1)), None, false).age(day(2026, 12, 3)), None);
        // The age isn't cached: it's worked out for the day it's served.
        assert_eq!(profile(born, None, false).age(day(2027, 8, 30)).as_deref(), Some("age 97"));
    }

    #[test]
    fn lives_from_claims() {
        let time = |time: &str| json!([{ "rank": "normal", "mainsnak": { "datavalue": { "value": { "time": time, "precision": 11 } } } }]);
        let life = Life::of(&json!({ "P569": time("+1930-08-30T00:00:00Z"), "P570": time("+2026-12-01T00:00:00Z") }));
        assert_eq!((life.born, life.died, life.dead), (Some(day(1930, 8, 30)), Some(day(2026, 12, 1)), true));
        let unknown = json!([{ "rank": "normal", "mainsnak": { "snaktype": "somevalue" } }]);
        let life = Life::of(&json!({ "P569": time("+1930-08-30T00:00:00Z"), "P570": unknown }));
        assert_eq!((life.died, life.dead), (None, true));
    }

    #[test]
    fn preferred_values_win() {
        let claims = json!({ "P1082": [
            { "rank": "normal", "mainsnak": { "datavalue": { "value": { "amount": "+1" } } } },
            { "rank": "preferred", "mainsnak": { "datavalue": { "value": { "amount": "+2" } } } },
            { "rank": "deprecated", "mainsnak": { "datavalue": { "value": { "amount": "+3" } } } },
        ] });
        assert_eq!(values(&claims, "P1082"), vec![&json!({ "amount": "+2" })]);
    }
}

// Against the real Wikipedia and Wikidata: lighthouse_config="" cargo test wikipedia -- --ignored --nocapture
#[cfg(test)]
mod live_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn looks_up_a_person() {
        let profile = fetch("kendrick lamar", "kendrick lamar").await.unwrap().expect("a profile");
        println!("{}", serde_json::to_string_pretty(&profile).unwrap());
        assert_eq!(profile.title, "Kendrick Lamar");
        assert_eq!(profile.born, Some(550886400000));
        assert!(profile.facts.iter().any(|fact| fact.label == "Born" && fact.value.starts_with("June 17, 1987")));
        assert!(fetch("rust async error", "rust async error").await.unwrap().is_none());
        // Companies don't get one; groups do.
        assert!(fetch("discord", "discord").await.unwrap().is_none());
        assert!(fetch("le sserafim", "le sserafim").await.unwrap().is_some());
        assert!(fetch("monty python", "monty python").await.unwrap().is_some());
        assert!(fetch("los angeles lakers", "los angeles lakers").await.unwrap().is_some());
        // Other names, and the "(rapper)" left off.
        for search in ["lisa", "lalisa manobal"] {
            assert_eq!(fetch(search, search).await.unwrap().map(|profile| profile.title).as_deref(), Some("Lisa"), "{search}");
        }
        assert_eq!(fetch("k.dot", "k dot").await.unwrap().map(|profile| profile.title).as_deref(), Some("Kendrick Lamar"));
        // The top match is a given name, not a person.
        assert!(fetch("jordan", "jordan").await.unwrap().is_none());

        let buffett = fetch("warren buffett", "warren buffett").await.unwrap().expect("a profile");
        println!("{:?} born {:?} died {:?}", buffett.facts, buffett.born, buffett.died);
        assert_eq!(buffett.born, Some(-1241481600000));

        let Ok((content_type, bytes)) = image(profile.image.as_deref().expect("an image")).await else { panic!("no image") };
        println!("image: {content_type}, {} bytes", bytes.len());
        assert!(content_type.starts_with("image/") && !bytes.is_empty());
        assert!(matches!(image("https://en.wikipedia.org/wiki/Kendrick_Lamar").await, Err(ImageError::NotAllowed(_))));
    }
}
