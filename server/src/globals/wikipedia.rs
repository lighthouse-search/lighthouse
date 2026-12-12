// The profile shown beside search results (an image, a summary and a few facts) when a search names a Wikipedia
// article, e.g. "kendrick lamar". Built from three public APIs, so the frontend never talks to Wikipedia itself:
//
//   1. Wikidata's search finds the item, by its name or any of its other names ("lalisa manobal" and "lisa" both find
//      Lisa, "k.dot" Kendrick Lamar). Only the top result counts, and only if the name it matched is the search,
//      ignoring case and punctuation, so "rust async error" doesn't get a profile. If Wikidata has nothing,
//      Wikipedia's search is tried the same way, against article titles (ignoring a "(disambiguator)") and redirects,
//      and its article's Wikidata item used.
//   2. If they have an English Wikipedia article of their own, its REST summary gives the title, first paragraph and
//      image. People without one ("Malia Obama" is a section of another article) still get a profile, from Wikidata
//      alone, without those.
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
// With `import = true`, profiles can also be imported from a Wikidata dump (globals/profile_import.rs), which finds
// people by names Wikidata's search doesn't (pseudonyms, ...). Searches look there first, and come here when it has
// nothing.
//
// Profile images are proxied through Lighthouse (image() below, /query/profile/image), so viewers' browsers don't
// contact Wikimedia either. Only images on Wikimedia's image hosts are fetched, so it can't proxy anything else.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use once_cell::sync::Lazy;
use opensearch::indices::{IndicesCreateParts, IndicesExistsParts};
use opensearch::{DeleteByQueryParts, DeleteParts, GetParts, IndexParts};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use crate::global::now_ms;
use crate::globals::profile_import;
use crate::{CONFIG_VALUE, ES};

pub const INDEX: &str = "lighthouse-profiles";
const DEFAULT_CACHE_HOURS: u64 = 168;
// Stored with each cached profile; ones stored with another version are looked up again. Bump it when what a
// profile is (or who gets one) changes.
const CACHE_VERSION: i64 = 25;
// Longer than any article title someone would search for.
const MAX_QUERY_LEN: usize = 100;
const MAX_VALUES_PER_FACT: usize = 5;
const MAX_EXTRACT_SENTENCES: usize = 2;
// About how long the first sentences should be: another is only added while they're shorter, and not if it takes
// them past MAX_EXTRACT_CHARS (a long one is left out, not cut off mid-sentence).
const EXTRACT_TARGET_CHARS: usize = 250;
const MAX_EXTRACT_CHARS: usize = 300;
const MAX_EXTRACT_LEN: usize = 600;
// Where Wikipedia's summaries point images. Exact hosts, not *.wikimedia.org, which also has wikis serving HTML.
const IMAGE_HOSTS: [&str; 2] = ["upload.wikimedia.org", "thumb.wikimedia.org"];
// Raster images only: an SVG can carry scripts, which would run on Lighthouse's origin if the proxy URL were opened.
const IMAGE_TYPES: [&str; 5] = ["image/jpeg", "image/png", "image/gif", "image/webp", "image/avif"];
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const API_HOSTS: [&str; 3] = ["en.wikipedia.org", "www.wikidata.org", "query.wikidata.org"];
pub(crate) const HUMAN: &str = "Q5";
// Performing arts group (girl group, musical duo, comedy troupe, ... are subclasses), sports team (basketball team,
// national football team, ...) and sports club (association football club, ...: Manchester United is a club, not a
// team). Not sports organization, which also has leagues and governing bodies.
pub(crate) const GROUP_CLASSES: [&str; 3] = ["Q105815710", "Q12973014", "Q847017"];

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
    // Who they've married (P26), shown under Born.
    #[serde(default)]
    pub spouses: Vec<Spouse>,
    // Their children (P40), shown under their spouses.
    #[serde(default)]
    pub children: Vec<Child>,
    // Their father (P22) and mother (P25), shown under their children.
    #[serde(default)]
    pub parents: Vec<Parent>,
    // A group's members (has part(s), P527), past and present.
    #[serde(default)]
    pub members: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
    // The years they joined and left (the statement's start and end time qualifiers), if Wikidata has them.
    pub start: Option<i64>,
    pub end: Option<i64>,
    // A thumbnail of their Commons image (P18), on Wikimedia's image hosts, for the image proxy. add_member_images()
    // adds it.
    pub image: Option<String>,
}

impl Profile {
    /// With their age on their death date if they've died, otherwise on their birth date, and their children's ages.
    /// Ages change, so they're added to profiles as they're served rather than cached with them.
    fn with_age(mut self, today: Date) -> Profile {
        if let Some(age) = age_text(self.born, self.died, self.dead, today) {
            let label = if self.dead { DIED_LABEL } else { BORN_LABEL };
            if let Some(fact) = self.facts.iter_mut().find(|fact| fact.label == label) {
                fact.value.push_str(&format!(" ({age})"));
            }
        }
        // Eldest first; ones Wikidata has no birth day for keep its order after them.
        self.children.sort_by_key(|child| (child.born.is_none(), child.born));
        // Only living children's: "aged 1" beside a child reads as their age now.
        for child in &mut self.children {
            child.age = if child.dead { None } else { age_text(child.born, child.died, child.dead, today) };
        }
        self
    }
}

// "age 96" if they're alive (at `today`), "aged 96" (at their death) if not. None without the days to work it out from.
fn age_text(born: Option<i64>, died: Option<i64>, dead: bool, today: Date) -> Option<String> {
    let born = Date::from_timestamp(born?);
    if dead {
        let (years, _) = age(born, Date::from_timestamp(died?))?;
        Some(format!("aged {years}"))
    } else {
        let (years, _) = age(born, today)?;
        // Older than anyone alive: Wikidata just doesn't say when they died.
        (years <= MAX_LIVING_AGE).then(|| format!("age {years}"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileFact {
    pub label: String,
    pub value: String,
    // The names in the value, in its order, for linking to a search for each ("Joe Biden", "Blackpink"). Empty for
    // facts that aren't linked (LINKED_FACTS).
    #[serde(default)]
    pub links: Vec<FactLink>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactLink {
    pub name: String,
    // What's in brackets after it in the value: "2016 – 2020" (YEARS_FACTS).
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spouse {
    pub name: String,
    // When they married and when it ended, as precisely as Wikidata knows: "April 4, 2008", "2015".
    pub start: Option<String>,
    pub end: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parent {
    // Their Wikidata item.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Child {
    // Their Wikidata item.
    pub id: String,
    pub name: String,
    // When they were born and died, like a profile's. Only for children with their own English Wikipedia article:
    // others are private people, whose birth dates aren't kept.
    #[serde(default)]
    pub born: Option<i64>,
    #[serde(default)]
    pub died: Option<i64>,
    #[serde(default)]
    pub dead: bool,
    // Worked out from born (and died) as the profile is served, like the profile's own age; never cached.
    #[serde(default, skip_deserializing)]
    pub age: Option<String>,
}

// Wikidata properties shown as facts, in this order, when the item has them.
enum Fact {
    // A date, then a place: "June 17, 1987, Compton".
    DateAndPlace(&'static str, &'static str, &'static str),
    // The years of a start and an end date property: "2010 – 2016", or "since 2016" without an end.
    Years(&'static str, &'static str, &'static str),
    // Every value of these properties (items, strings or monolingual text), joined.
    Values(&'static str, &'static [&'static str], &'static str),
    // Every value of a property, most recent first by its statements' start (or end) time qualifiers; undated ones last.
    Latest(&'static str, &'static str, &'static str),
    // A qualifier on the statements of a property with this value, most recent first: the running mates (P6149) on
    // "position held: President of the United States".
    Qualifier(&'static str, &'static str, &'static str, &'static str, &'static str),
}

const BORN: &str = "P569";
const DIED: &str = "P570";
const BORN_LABEL: &str = "Born";
const DIED_LABEL: &str = "Died";
const SPOUSE: &str = "P26";
const CHILD: &str = "P40";
const MAX_CHILDREN: usize = 10;
const EDUCATED_AT: &str = "P69";
// Universities, colleges, business and law schools, ... and not high schools.
const HIGHER_EDUCATION: &str = "Q38723";
const HAS_PART: &str = "P527";
const MAX_MEMBERS: usize = 20;
const IMAGE: &str = "P18";
// A size Wikimedia keeps thumbnails at (others are made on request, and can be refused), about twice what's shown.
const MEMBER_IMAGE_WIDTH: u32 = 250;
const FATHER: &str = "P22";
const MOTHER: &str = "P25";
// The badge on a sitelink to a redirect: "Malia Obama" is a section of "Family of Barack Obama", not an article.
const REDIRECT_BADGE: &str = "Q70894304";
// The qualifiers on a spouse statement saying when the marriage started and ended.
const START_TIME: &str = "P580";
const END_TIME: &str = "P582";
const MAX_SPOUSES: usize = 10;

// Facts whose values are people or groups, each linked to a search for them.
const LINKED_FACTS: [&str; 2] = ["Member of", "Vice President"];
// Facts with the years each value's statement started and ended after it: "Blackpink (since 2016)".
const YEARS_FACTS: [&str; 1] = ["Member of"];

const FACTS: &[Fact] = &[
    Fact::DateAndPlace(BORN_LABEL, BORN, "P19"),
    Fact::DateAndPlace(DIED_LABEL, DIED, "P20"),
    // Off for now.
    // Fact::Values("Birth name", &["P1477"], ", "),
    // Fact::Values("Other names", &["P742", "P1449"], " • "),
    // Fact::Values("Occupations", &["P106"], ", "),
    // Work period (start) and work period (end).
    Fact::Years("Years active", "P2031", "P2032"),
    // The bands and groups an artist is in ("Blackpink"), and for others the academies, parties, ... they belong to.
    Fact::Values("Member of", &["P463"], " • "),
    // Politicians'.
    Fact::Values("Political party", &["P102"], ", "),
    Fact::Latest("Positions held", "P39", ", "),
    Fact::Qualifier("Vice President", "P39", "Q11696", "P6149", " • "),
    // The universities and colleges they went to, most recent first (only_universities() leaves out their schools).
    Fact::Latest("Education", EDUCATED_AT, ", "),
    Fact::DateAndPlace("Founded", "P571", "P740"),
    Fact::Values("Founders", &["P112"], ", "),
];

pub fn enabled() -> bool {
    CONFIG_VALUE.profiles.as_ref().map(|profiles| profiles.wikipedia).unwrap_or(true)
}

pub(crate) fn cache_for() -> Duration {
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

    if profile_import::enabled() {
        match profile_import::profile(&key).await {
            Ok(Some(profile)) => return Ok(with_age(profile)),
            Ok(None) => {}
            Err(e) => log::warn!("imported profiles: {e}"),
        }
    }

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
    if let Some(item) = find_on_wikidata(query, key).await? {
        return item_profile(&item).await;
    }
    let Some(title) = find_on_wikipedia(query, key).await? else { return Ok(None) };
    let Some(summary) = summary(&title).await? else { return Ok(None) };
    // Without a Wikidata item, there's no telling what it is.
    let Some(item) = summary["wikibase_item"].as_str() else { return Ok(None) };
    item_profile(item).await
}

/// The profile for a Wikidata item, if it's a person or group: with Wikipedia's summary of their English article if
/// they have one of their own, otherwise from Wikidata alone, without the first sentences or image ("Malia Obama" is
/// a section of "Family of Barack Obama", not an article).
pub(crate) async fn item_profile(item: &str) -> Result<Option<Profile>, String> {
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbgetentities"), ("ids", item), ("props", "claims|labels|descriptions|sitelinks"),
        ("languages", "en|mul"), ("sitefilter", "enwiki"), ("format", "json"),
    ]).unwrap();
    let entities = get_json(url).await?;
    let entity = &entities["entities"][item];
    let mut claims = entity["claims"].clone();
    if !is_person_or_group(&claims).await? {
        return Ok(None);
    }
    let universities = universities(&schools(&claims)).await?;
    only_universities(&mut claims, &universities);
    let claims = &claims;
    let title = article_title(&entity["sitelinks"]["enwiki"]);
    let Some(name) = english(&entity["labels"]).or_else(|| title.clone()) else { return Ok(None) };
    let labels = labels(&fact_items(claims)).await?;
    let mut profile = from_claims(item, title.as_deref(), &name, english(&entity["descriptions"]), claims, &labels);
    add_lives(&mut profile.children).await?;
    add_member_images(&mut profile.members).await?;
    match title {
        Some(title) => Ok(Some(fill(profile.clone(), &title, item).await?.unwrap_or_else(|| without_article(profile, item)))),
        None => Ok(Some(profile)),
    }
}

/// The title of an English Wikipedia sitelink, unless it's to a redirect (a section of another article).
pub(crate) fn article_title(sitelink: &Value) -> Option<String> {
    let redirect = sitelink["badges"].as_array().is_some_and(|badges| badges.iter().any(|badge| badge == REDIRECT_BADGE));
    if redirect { None } else { non_empty(&sitelink["title"]) }
}

/// An English (or multilingual) label or description.
pub(crate) fn english(texts: &Value) -> Option<String> {
    non_empty(&texts["en"]["value"]).or_else(|| non_empty(&texts["mul"]["value"]))
}

/// A profile whose English article turned out not to be its own: linked to its Wikidata item instead.
pub(crate) fn without_article(mut profile: Profile, item: &str) -> Profile {
    profile.url = wikidata_url(item);
    profile
}

fn wikidata_url(item: &str) -> String {
    format!("https://www.wikidata.org/wiki/{item}")
}

// When the children with an English Wikipedia article were born and died, from Wikidata.
async fn add_lives(children: &mut [Child]) -> Result<(), String> {
    if children.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = children.iter().map(|child| child.id.as_str()).collect();
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbgetentities"), ("ids", &ids.join("|")), ("props", "claims|sitelinks"), ("sitefilter", "enwiki"),
        ("format", "json"),
    ]).unwrap();
    let entities = &get_json(url).await?["entities"];
    for child in children {
        let entity = &entities[&child.id];
        if entity["sitelinks"].get("enwiki").is_some() {
            (child.born, child.died, child.dead) = lifetime(&entity["claims"]);
        }
    }
    Ok(())
}

/// Adds a thumbnail of each member's Commons image, for the ones Wikidata has one for.
pub(crate) async fn add_member_images(members: &mut [Member]) -> Result<(), String> {
    if members.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = members.iter().map(|member| member.id.as_str()).collect();
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbgetentities"), ("ids", &ids.join("|")), ("props", "claims"), ("format", "json"),
    ]).unwrap();
    let entities = &get_json(url).await?["entities"];
    for member in members {
        member.image = values(&entities[&member.id]["claims"], IMAGE).first()
            .and_then(|file| file.as_str())
            .and_then(|file| commons_thumbnail(file, MEMBER_IMAGE_WIDTH));
    }
    Ok(())
}

// The URL of a Commons file's thumbnail, which is at a path from the MD5 of its name (spaces as underscores):
// "Zayn Wiki (cropped).jpg" is at upload.wikimedia.org/wikipedia/commons/thumb/1/10/Zayn_Wiki_(cropped).jpg/250px-....
// SVGs' thumbnails are PNGs.
fn commons_thumbnail(file: &str, width: u32) -> Option<String> {
    use md5::{Digest, Md5};
    let file = file.trim().replace(' ', "_");
    if file.is_empty() {
        return None;
    }
    let hash: String = Md5::digest(file.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect();
    let thumbnail = if file.to_lowercase().ends_with(".svg") { format!("{width}px-{file}.png") } else { format!("{width}px-{file}") };
    let mut url = Url::parse("https://upload.wikimedia.org/").unwrap();
    url.path_segments_mut().unwrap()
        .pop_if_empty()
        .extend(["wikipedia", "commons", "thumb", &hash[..1], &hash[..2], &file, &thumbnail]);
    Some(url.to_string())
}

/// When someone was born and died (ms since the epoch, if Wikidata has the days), and whether they've died.
pub(crate) fn lifetime(claims: &Value) -> (Option<i64>, Option<i64>, bool) {
    let life = Life::of(claims);
    (life.born.and_then(Date::timestamp), life.died.and_then(Date::timestamp), life.dead)
}

/// The profile with what Wikipedia's summary of its article adds (its first sentences and image, which imported
/// profiles don't have). None if the article isn't one any more, or isn't about Wikidata's `item`: a title can
/// redirect to another article ("Malia Obama" to "Family of Barack Obama").
pub(crate) async fn fill(profile: Profile, title: &str, item: &str) -> Result<Option<Profile>, String> {
    let Some(summary) = summary(title).await? else { return Ok(None) };
    if summary["wikibase_item"].as_str() != Some(item) {
        return Ok(None);
    }
    Ok(with_summary(profile, &summary))
}

/// A profile from an item's Wikidata claims and the labels of the items they name (fact_items()), without what
/// Wikipedia's summary adds. Titled and linked by its English article (`title`) if it has one, otherwise by its name
/// and Wikidata item.
pub(crate) fn from_claims(item: &str, title: Option<&str>, name: &str, description: Option<String>, claims: &Value, labels: &HashMap<String, String>) -> Profile {
    // "Lisa (rapper)" is shown as "Lisa".
    let shown = title.map(without_disambiguator).unwrap_or(name);
    let url = match title {
        Some(title) => {
            let mut url = Url::parse("https://en.wikipedia.org/wiki/").unwrap();
            url.path_segments_mut().unwrap().pop_if_empty().push(&title.replace(' ', "_"));
            url.to_string()
        }
        None => wikidata_url(item),
    };
    let life = Life::of(claims);
    Profile {
        title: shown.to_string(),
        description,
        extract: None,
        image: None,
        url,
        facts: facts(claims, shown, labels),
        born: life.born.and_then(Date::timestamp),
        died: life.died.and_then(Date::timestamp),
        dead: life.dead,
        spouses: spouses(claims, labels),
        children: children(claims, labels),
        parents: parents(claims, labels),
        members: members(claims, labels),
    }
}

// Wikipedia's summary of the article: its title, description, first paragraph, image and Wikidata item. None if it
// isn't an article about one thing.
async fn summary(title: &str) -> Result<Option<Value>, String> {
    let mut summary_url = Url::parse("https://en.wikipedia.org/api/rest_v1/page/summary/").unwrap();
    summary_url.path_segments_mut().unwrap().pop_if_empty().push(&title.replace(' ', "_"));
    let summary = get_json(summary_url).await?;
    // A disambiguation page ("Mercury") isn't about one thing.
    Ok((summary["type"].as_str() == Some("standard")).then_some(summary))
}

fn with_summary(mut profile: Profile, summary: &Value) -> Option<Profile> {
    profile.title = summary["title"].as_str().map(without_disambiguator)?.to_string();
    profile.url = summary["content_urls"]["desktop"]["page"].as_str()?.to_string();
    profile.description = non_empty(&summary["description"]).or(profile.description);
    profile.extract = crate::globals::text::crop_string(
        non_empty(&summary["extract"]).map(|extract| first_sentences(&extract)),
        MAX_EXTRACT_LEN,
    );
    profile.image = non_empty(&summary["thumbnail"]["source"]);
    Some(profile)
}

// The top Wikidata item, if the name it matched (its label or an alias) is the search.
async fn find_on_wikidata(query: &str, key: &str) -> Result<Option<String>, String> {
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbsearchentities"), ("search", query), ("language", "en"), ("uselang", "en"), ("type", "item"),
        ("limit", "1"), ("format", "json"),
    ]).unwrap();
    let response = get_json(url).await?;

    let Some(top) = response["search"].get(0) else { return Ok(None) };
    let (Some(item), Some(matched)) = (top["id"].as_str(), top["match"]["text"].as_str()) else { return Ok(None) };
    Ok((normalise(matched) == key).then(|| item.to_string()))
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
    // Ids go into the query, so only well-formed ones.
    let classes: Vec<String> = classes.into_iter()
        .filter(|id| is_item_id(id))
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

// "Q" and digits.
fn is_item_id(id: &str) -> bool {
    id.len() > 1 && id.starts_with('Q') && id[1..].chars().all(|c| c.is_ascii_digit())
}

/// Every school the claims say they went to (educated at), whatever the statement's rank.
pub(crate) fn schools(claims: &Value) -> Vec<String> {
    claims[EDUCATED_AT].as_array().into_iter().flatten()
        .filter_map(|statement| statement["mainsnak"]["datavalue"]["value"]["id"].as_str())
        .map(str::to_string)
        .collect()
}

/// Which of these schools are universities, colleges, ... (an instance of a kind of higher education institution), by
/// the Wikidata Query Service, in chunks.
pub(crate) async fn universities(schools: &[String]) -> Result<HashSet<String>, String> {
    let schools: Vec<&String> = schools.iter().filter(|id| is_item_id(id)).collect();
    let mut found = HashSet::new();
    for chunk in schools.chunks(200) {
        let values: Vec<String> = chunk.iter().map(|id| format!("wd:{id}")).collect();
        let sparql = format!(
            "SELECT DISTINCT ?school WHERE {{ VALUES ?school {{ {} }} ?school wdt:P31/wdt:P279* wd:{HIGHER_EDUCATION} . }}",
            values.join(" ")
        );
        let url = Url::parse_with_params("https://query.wikidata.org/sparql", &[("query", sparql.as_str()), ("format", "json")]).unwrap();
        let response = get_json(url).await?;
        let bindings = response["results"]["bindings"].as_array().ok_or_else(|| "the Wikidata Query Service didn't answer".to_string())?;
        found.extend(bindings.iter()
            .filter_map(|binding| binding["school"]["value"].as_str()?.rsplit('/').next())
            .map(str::to_string));
    }
    Ok(found)
}

/// Leaves only the universities among the schools they went to.
pub(crate) fn only_universities(claims: &mut Value, universities: &HashSet<String>) {
    if let Some(statements) = claims.get_mut(EDUCATED_AT).and_then(Value::as_array_mut) {
        statements.retain(|statement| statement["mainsnak"]["datavalue"]["value"]["id"].as_str().is_some_and(|id| universities.contains(id)));
    }
}

/// The Wikidata properties facts (and spouses) are made from.
pub(crate) fn fact_properties() -> impl Iterator<Item = &'static str> {
    FACTS.iter().flat_map(|fact| match fact {
        Fact::DateAndPlace(_, date, place) => vec![*date, *place],
        Fact::Years(_, start, end) => vec![*start, *end],
        Fact::Values(_, properties, _) => properties.to_vec(),
        Fact::Latest(_, property, _) | Fact::Qualifier(_, property, _, _, _) => vec![*property],
    }).chain([SPOUSE, CHILD, FATHER, MOTHER, HAS_PART])
}

/// The items the facts name (places, occupations, ..., and spouses), which they need the labels of.
pub(crate) fn fact_items(claims: &Value) -> Vec<String> {
    let item = |statement: &&Value| statement["mainsnak"]["datavalue"]["value"]["id"].as_str().map(str::to_string);
    let mut ids: Vec<String> = Vec::new();
    for id in statements(claims, SPOUSE).iter().take(MAX_SPOUSES).filter_map(item)
        .chain(statements(claims, CHILD).iter().take(MAX_CHILDREN).filter_map(item))
        .chain([FATHER, MOTHER].iter().flat_map(|property| statements(claims, property).into_iter().take(1)).filter_map(|statement| item(&statement)))
        .chain(member_statements(claims).iter().take(MAX_MEMBERS).filter_map(item))
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for fact in FACTS {
        let shown = match fact {
            Fact::DateAndPlace(_, _, place) => values(claims, place).into_iter().take(1).collect(),
            Fact::Years(..) => Vec::new(),
            _ => fact_values(fact, claims).into_iter().map(|(value, _)| value).take(MAX_VALUES_PER_FACT).collect::<Vec<_>>(),
        };
        for value in shown {
            if let Some(id) = value["id"].as_str() {
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// The items' English labels (the ones that have one).
pub(crate) async fn labels(ids: &[String]) -> Result<HashMap<String, String>, String> {
    let mut labels = HashMap::new();
    // wbgetentities takes up to 50 ids.
    for chunk in ids.chunks(50) {
        let entities = wikidata(&chunk.iter().map(String::as_str).collect::<Vec<_>>(), "labels").await?;
        for id in chunk {
            // Many people only have a multilingual label ("Karina", of aespa), no English one.
            if let Some(label) = english(&entities[id]["labels"]) {
                labels.insert(id.clone(), label);
            }
        }
    }
    Ok(labels)
}

fn facts(claims: &Value, title: &str, labels: &HashMap<String, String>) -> Vec<ProfileFact> {
    let label = |value: &Value| -> Option<String> {
        if let Some(id) = value["id"].as_str() {
            return labels.get(id).cloned();
        }
        // Strings, or monolingual text.
        non_empty(value).or_else(|| non_empty(&value["text"]))
    };

    let mut facts = Vec::new();
    for fact in FACTS {
        let (label_text, value, links) = match fact {
            Fact::DateAndPlace(label_text, date, place) => {
                let date = values(claims, date).first().and_then(|value| Date::parse(value));
                let place = values(claims, place).first().and_then(|value| label(value));
                let parts: Vec<String> = [date.map(Date::format), place].into_iter().flatten().collect();
                (*label_text, parts.join(", "), Vec::new())
            }
            Fact::Years(label_text, start, end) => {
                let year = |property: &str| values(claims, property).first().and_then(|value| Date::parse(value)).map(|date| date.year);
                (*label_text, year_range(year(start), year(end)).unwrap_or_default(), Vec::new())
            }
            Fact::Values(label_text, _, separator) | Fact::Latest(label_text, _, separator) | Fact::Qualifier(label_text, _, _, _, separator) => {
                let mut parts: Vec<FactLink> = Vec::new();
                for (value, statement) in fact_values(fact, claims) {
                    if let Some(name) = label(value) {
                        if !parts.iter().any(|part| part.name == name) && parts.len() < MAX_VALUES_PER_FACT {
                            let note = if YEARS_FACTS.contains(label_text) { years(statement) } else { None };
                            parts.push(FactLink { name, note });
                        }
                    }
                }
                // Most people's birth name is their article's title.
                if *label_text == "Birth name" && parts.iter().any(|part| part.name == title) {
                    continue;
                }
                let value = parts.iter()
                    .map(|part| match &part.note {
                        Some(note) => format!("{} ({note})", part.name),
                        None => part.name.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(separator);
                let links = if LINKED_FACTS.contains(label_text) { parts } else { Vec::new() };
                (*label_text, value, links)
            }
        };
        if !value.is_empty() {
            facts.push(ProfileFact { label: label_text.to_string(), value, links });
        }
    }
    facts
}

// A Values, Latest or Qualifier fact's values, in the order they're shown, each with the statement it's from.
fn fact_values<'a>(fact: &Fact, claims: &'a Value) -> Vec<(&'a Value, &'a Value)> {
    let with_statement = |statement: &'a Value| Some((statement["mainsnak"]["datavalue"].get("value")?, statement));
    match fact {
        Fact::Values(_, properties, _) => properties.iter()
            .flat_map(|property| statements(claims, property))
            .filter_map(with_statement)
            .collect(),
        Fact::Latest(_, property, _) => latest_first(statements(claims, property)).into_iter()
            .filter_map(with_statement)
            .collect(),
        // Every term in the position (each its own statement, whatever its rank, so an earlier term isn't hidden by
        // Wikidata preferring the current one), most recent first.
        Fact::Qualifier(_, property, item, qualifier, _) => {
            let held = claims[property].as_array().into_iter().flatten()
                .filter(|statement| statement["rank"].as_str() != Some("deprecated"))
                .filter(|statement| statement["mainsnak"]["datavalue"]["value"]["id"].as_str() == Some(item))
                .collect();
            latest_first(held).into_iter()
                .flat_map(|statement| statement["qualifiers"][qualifier].as_array().into_iter().flatten().map(move |snak| (snak, statement)))
                .filter_map(|(snak, statement)| Some((snak["datavalue"].get("value")?, statement)))
                .collect()
        }
        Fact::DateAndPlace(..) | Fact::Years(..) => Vec::new(),
    }
}

// A statement's years, from its start and end time qualifiers.
fn years(statement: &Value) -> Option<String> {
    let year = |qualifier: &str| Date::parse(&statement["qualifiers"][qualifier][0]["datavalue"]["value"]).map(|date| date.year);
    year_range(year(START_TIME), year(END_TIME))
}

// "2016 – 2020", "since 2016" or "until 2020"; None without either.
fn year_range(start: Option<i64>, end: Option<i64>) -> Option<String> {
    match (start, end) {
        (Some(start), Some(end)) if start == end => Some(start.to_string()),
        (Some(start), Some(end)) => Some(format!("{start} – {end}")),
        (Some(start), None) => Some(format!("since {start}")),
        (None, Some(end)) => Some(format!("until {end}")),
        (None, None) => None,
    }
}

// Statements, the one that started (or, without a start, ended) most recently first. Undated ones keep Wikidata's
// order after them.
fn latest_first(mut statements: Vec<&Value>) -> Vec<&Value> {
    let when = |statement: &Value| {
        [START_TIME, END_TIME].iter()
            .find_map(|qualifier| Date::parse(&statement["qualifiers"][qualifier][0]["datavalue"]["value"]))
            .map(|date| (date.year, date.month.unwrap_or(0), date.day.unwrap_or(0)))
    };
    // Stable, so ties keep Wikidata's order; None sorts before every date, so reversing puts undated ones last.
    statements.sort_by_key(|statement| std::cmp::Reverse(when(statement)));
    statements
}

// Who they've married, in Wikidata's order, with when (the statements' start and end time qualifiers). Spouses
// Wikidata doesn't name ("unknown value") or has no English label for are left out.
fn spouses(claims: &Value, labels: &HashMap<String, String>) -> Vec<Spouse> {
    statements(claims, SPOUSE).into_iter()
        .filter_map(|statement| {
            let id = statement["mainsnak"]["datavalue"]["value"]["id"].as_str()?;
            let date = |qualifier: &str| Date::parse(&statement["qualifiers"][qualifier][0]["datavalue"]["value"]).map(Date::format);
            Some(Spouse { name: labels.get(id)?.clone(), start: date(START_TIME), end: date(END_TIME) })
        })
        .take(MAX_SPOUSES)
        .collect()
}

// Their children, in Wikidata's order, without when they were born (add_lives() adds that). Ones Wikidata doesn't name
// or has no English label for are left out.
fn children(claims: &Value, labels: &HashMap<String, String>) -> Vec<Child> {
    values(claims, CHILD).into_iter()
        .filter_map(|value| {
            let id = value["id"].as_str()?;
            Some(Child { id: id.to_string(), name: labels.get(id)?.clone(), born: None, died: None, dead: false, age: None })
        })
        .take(MAX_CHILDREN)
        .collect()
}

// A group's members, in Wikidata's order: every statement, whatever its rank, so former members aren't hidden by
// Wikidata preferring current ones.
fn member_statements(claims: &Value) -> Vec<&Value> {
    claims[HAS_PART].as_array().into_iter().flatten()
        .filter(|statement| statement["rank"].as_str() != Some("deprecated"))
        .collect()
}

// Its members with the years they joined and left, without their images (add_member_images() adds those). Ones
// Wikidata doesn't name or has no English label for are left out.
fn members(claims: &Value, labels: &HashMap<String, String>) -> Vec<Member> {
    let mut members: Vec<Member> = Vec::new();
    for statement in member_statements(claims).into_iter().take(MAX_MEMBERS) {
        let Some(id) = statement["mainsnak"]["datavalue"]["value"]["id"].as_str() else { continue };
        let Some(name) = labels.get(id) else { continue };
        if members.iter().any(|member| member.id == id) {
            continue;
        }
        let year = |qualifier: &str| Date::parse(&statement["qualifiers"][qualifier][0]["datavalue"]["value"]).map(|date| date.year);
        members.push(Member { id: id.to_string(), name: name.clone(), start: year(START_TIME), end: year(END_TIME), image: None });
    }
    members
}

// Their father, then mother (one each), for the ones Wikidata names and has an English label for.
fn parents(claims: &Value, labels: &HashMap<String, String>) -> Vec<Parent> {
    [FATHER, MOTHER].iter()
        .filter_map(|property| {
            let id = values(claims, property).first()?["id"].as_str()?;
            Some(Parent { id: id.to_string(), name: labels.get(id)?.clone() })
        })
        .collect()
}

// A property's statements: the preferred ones if any are, otherwise the normal ones (never deprecated ones).
fn statements<'a>(claims: &'a Value, property: &str) -> Vec<&'a Value> {
    let Some(statements) = claims[property].as_array() else { return Vec::new() };
    let with_rank = |rank: &str| -> Vec<&'a Value> {
        statements.iter().filter(|statement| statement["rank"].as_str() == Some(rank)).collect()
    };
    let preferred = with_rank("preferred");
    if preferred.is_empty() { with_rank("normal") } else { preferred }
}

// Those statements' values.
pub(crate) fn values<'a>(claims: &'a Value, property: &str) -> Vec<&'a Value> {
    statements(claims, property).into_iter()
        .filter_map(|statement| statement["mainsnak"]["datavalue"].get("value"))
        .collect()
}

async fn wikidata(ids: &[&str], props: &str) -> Result<Value, String> {
    let url = Url::parse_with_params("https://www.wikidata.org/w/api.php", &[
        ("action", "wbgetentities"), ("ids", &ids.join("|")), ("props", props), ("languages", "en|mul"),
        ("format", "json"),
    ]).unwrap();
    Ok(get_json(url).await?["entities"].take())
}

pub(crate) async fn get_json(url: Url) -> Result<Value, String> {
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
pub(crate) fn normalise(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

// "Mercury (planet)" -> "Mercury".
pub(crate) fn without_disambiguator(title: &str) -> &str {
    match title.rfind(" (") {
        Some(index) if title.ends_with(')') => &title[..index],
        _ => title,
    }
}

// The first `count` sentences of `text`. A sentence ends at '.', '!' or '?' followed by a space and a capital letter
// (or digit or quote), except after an initial ("J. R. R. Tolkien"), a title ("Dr. Smith") or an abbreviation with
// dots in it ("the U.S. Army").
// The first sentence, and up to MAX_EXTRACT_SENTENCES in all while they're under EXTRACT_TARGET_CHARS: a short first
// sentence ("Lisa is a Thai rapper.") gets the next, but not one that would make it too long to read at a glance.
fn first_sentences(text: &str) -> String {
    let length = |end: usize| text[..end].chars().count();
    let mut ends = sentence_ends(text).into_iter().chain([text.len()]);
    let mut end = ends.next().unwrap_or(text.len());
    for next in ends.take(MAX_EXTRACT_SENTENCES - 1) {
        if length(end) >= EXTRACT_TARGET_CHARS || length(next) > MAX_EXTRACT_CHARS {
            break;
        }
        end = next;
    }
    text[..end].to_string()
}

// Where each sentence but the last ends (just after its full stop, ! or ?), skipping initials ("J. R. R."), titles
// ("Dr.") and abbreviations ("U.S.").
fn sentence_ends(text: &str) -> Vec<usize> {
    const TITLES: [&str; 8] = ["Mr", "Mrs", "Ms", "Dr", "St", "Jr", "Sr", "Mt"];
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut ends = Vec::new();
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
        ends.push(index + c.len_utf8());
    }
    ends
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
    fn sentences_end_at_their_full_stops() {
        let sentences = |text: &str| -> Vec<String> {
            let mut start = 0;
            sentence_ends(text).into_iter().chain([text.len()]).map(|end| { let sentence = text[start..end].trim().to_string(); start = end; sentence }).collect()
        };
        assert_eq!(sentences("One. Two! Three? Four."), ["One.", "Two!", "Three?", "Four."]);
        assert_eq!(sentences("J. R. R. Tolkien was a writer. He was born in 1892."), ["J. R. R. Tolkien was a writer.", "He was born in 1892."]);
        assert_eq!(sentences("He served in the U.S. Army. Dr. Smith said so."), ["He served in the U.S. Army.", "Dr. Smith said so."]);
        assert_eq!(sentences("It costs 1.5 dollars. A lot."), ["It costs 1.5 dollars.", "A lot."]);
    }

    #[test]
    fn the_first_sentences() {
        // Short ones get the next sentence, but no more than two.
        assert_eq!(first_sentences("One. Two! Three? Four."), "One. Two!");
        assert_eq!(first_sentences("J. R. R. Tolkien was a writer. He was born in 1892. Next."), "J. R. R. Tolkien was a writer. He was born in 1892.");
        // A first sentence that's already long enough is on its own.
        let xg = "XG is a Japanese vocal group formed by Xgalx, a subsidiary of Avex, consisting of seven members: Jurin, Chisa, \
            Hinata, Harvey, Juria, Maya, and Cocona. Describing themselves as a global group, XG promotes music under the \
            self-coined concept of \"X-Pop\", with an official discography performed entirely in English.";
        assert_eq!(first_sentences(xg), "XG is a Japanese vocal group formed by Xgalx, a subsidiary of Avex, consisting of seven members: Jurin, Chisa, \
            Hinata, Harvey, Juria, Maya, and Cocona.");
        // A short first sentence doesn't get a second that would make it too long.
        let long = format!("Lisa is a Thai rapper. {}.", "And more ".repeat(MAX_EXTRACT_CHARS / 9).trim());
        assert_eq!(first_sentences(&long), "Lisa is a Thai rapper.");
        assert_eq!(first_sentences("Lisa is a Thai rapper. She is in Blackpink."), "Lisa is a Thai rapper. She is in Blackpink.");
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
                ProfileFact { label: BORN_LABEL.to_string(), value: "August 30, 1930, Omaha".to_string(), links: vec![] },
                ProfileFact { label: DIED_LABEL.to_string(), value: "December 1, 2026, Omaha".to_string(), links: vec![] },
            ],
            born,
            died,
            dead,
            spouses: Vec::new(),
            children: Vec::new(),
            parents: Vec::new(),
            members: Vec::new(),
        };
        let facts = |profile: Profile| profile.with_age(day(2026, 12, 3)).facts.into_iter().map(|fact| fact.value).collect::<Vec<_>>();
        let born = ms(day(1930, 8, 30));

        assert_eq!(facts(profile(born, None, false)), ["August 30, 1930, Omaha (age 96)", "December 1, 2026, Omaha"]);
        assert_eq!(facts(profile(born, ms(day(2026, 12, 1)), true)), ["August 30, 1930, Omaha", "December 1, 2026, Omaha (aged 96)"]);
        // Died, but not on a known day: no age, rather than one as if they were alive.
        assert_eq!(facts(profile(born, None, true)), ["August 30, 1930, Omaha", "December 1, 2026, Omaha"]);
        // Born in 1700 with no death date isn't alive at 326.
        assert_eq!(age_text(ms(day(1700, 1, 1)), None, false, day(2026, 12, 3)), None);
        // The age isn't cached: it's worked out for the day it's served.
        assert_eq!(age_text(born, None, false, day(2027, 8, 30)).as_deref(), Some("age 97"));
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

    #[test]
    fn positions_most_recent_first() {
        let time = |time: &str, precision: u64| json!([{ "datavalue": { "value": { "time": time, "precision": precision } } }]);
        let position = |id: &str, qualifiers: Value| json!({ "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": id } } }, "qualifiers": qualifiers });
        let claims = json!({ "P39": [
            position("Q1", json!({ "P580": time("+2020-10-17T00:00:00Z", 11), "P582": time("+2023-10-14T00:00:00Z", 11) })),
            position("Q2", json!({})),
            position("Q3", json!({ "P580": time("+2023-11-27T00:00:00Z", 11) })),
            // Only when it ended, which still dates it.
            position("Q4", json!({ "P582": time("+2021-00-00T00:00:00Z", 9) })),
        ] });
        let ids: Vec<&str> = fact_values(&Fact::Latest("Positions held", "P39", ", "), &claims).iter().filter_map(|(value, _)| value["id"].as_str()).collect();
        assert_eq!(ids, ["Q3", "Q4", "Q1", "Q2"]);
    }

    #[test]
    fn running_mates_of_every_term_most_recent_first() {
        let time = |time: &str| json!([{ "datavalue": { "value": { "time": time, "precision": 11 } } }]);
        let mate = |id: &str| json!([{ "datavalue": { "value": { "id": id } } }]);
        let term = |rank: &str, position: &str, qualifiers: Value| json!({ "rank": rank, "mainsnak": { "datavalue": { "value": { "id": position } } }, "qualifiers": qualifiers });
        let claims = json!({ "P39": [
            term("normal", "Q11696", json!({ "P580": time("+2017-01-20T00:00:00Z"), "P6149": mate("Q1") })),
            // Wikidata preferring the current term doesn't hide the earlier one.
            term("preferred", "Q11696", json!({ "P580": time("+2025-01-20T00:00:00Z"), "P6149": mate("Q2") })),
            term("deprecated", "Q11696", json!({ "P6149": mate("Q3") })),
            // Another position's running mate.
            term("normal", "Q4", json!({ "P6149": mate("Q5") })),
        ] });
        let facts = facts(&claims, "Someone", &HashMap::from([("Q1".to_string(), "Mike Pence".to_string()), ("Q2".to_string(), "JD Vance".to_string())]));
        let vice = facts.iter().find(|fact| fact.label == "Vice President").map(|fact| fact.value.as_str());
        assert_eq!(vice, Some("JD Vance • Mike Pence"));
        let links: Option<Vec<String>> = facts.iter().find(|fact| fact.label == "Vice President").map(|fact| fact.links.iter().map(|link| link.name.clone()).collect());
        assert_eq!(links, Some(vec!["JD Vance".to_string(), "Mike Pence".to_string()]));
        assert_eq!(fact_items(&claims).iter().filter(|id| ["Q1", "Q2"].contains(&id.as_str())).count(), 2);
    }

    #[test]
    fn groups_they_are_in_are_linked_with_years() {
        let time = |time: &str, precision: u64| json!([{ "datavalue": { "value": { "time": time, "precision": precision } } }]);
        let group = |id: &str, qualifiers: Value| json!({ "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": id } } }, "qualifiers": qualifiers });
        let claims = json!({ "P463": [
            group("Q1", json!({ "P580": time("+2016-08-08T00:00:00Z", 11) })),
            group("Q2", json!({ "P580": time("+2010-00-00T00:00:00Z", 9), "P582": time("+2014-00-00T00:00:00Z", 9) })),
            group("Q3", json!({ "P582": time("+2009-00-00T00:00:00Z", 9) })),
            group("Q4", json!({})),
        ] });
        let labels = HashMap::from([
            ("Q1".to_string(), "Blackpink".to_string()), ("Q2".to_string(), "Before".to_string()),
            ("Q3".to_string(), "Earlier".to_string()), ("Q4".to_string(), "Undated".to_string()),
        ]);
        let facts = facts(&claims, "Rosé", &labels);
        let member = facts.iter().find(|fact| fact.label == "Member of").expect("a Member of fact");
        assert_eq!(member.value, "Blackpink (since 2016) • Before (2010 – 2014) • Earlier (until 2009) • Undated");
        let link = |name: &str, note: Option<&str>| FactLink { name: name.to_string(), note: note.map(str::to_string) };
        assert_eq!(member.links, [link("Blackpink", Some("since 2016")), link("Before", Some("2010 – 2014")), link("Earlier", Some("until 2009")), link("Undated", None)]);
    }

    #[test]
    fn years_active() {
        let time = |time: &str, precision: u64| json!([{ "rank": "normal", "mainsnak": { "datavalue": { "value": { "time": time, "precision": precision } } } }]);
        let years = |claims: Value| facts(&claims, "Someone", &HashMap::new()).into_iter().find(|fact| fact.label == "Years active").map(|fact| fact.value);
        assert_eq!(years(json!({ "P2031": time("+2010-07-23T00:00:00Z", 11), "P2032": time("+2016-00-00T00:00:00Z", 9) })).as_deref(), Some("2010 – 2016"));
        assert_eq!(years(json!({ "P2031": time("+2016-00-00T00:00:00Z", 9) })).as_deref(), Some("since 2016"));
        assert_eq!(years(json!({})), None);
    }

    #[test]
    fn members_with_years() {
        let time = |time: &str| json!([{ "datavalue": { "value": { "time": time, "precision": 9 } } }]);
        let member = |rank: &str, id: &str, qualifiers: Value| json!({ "rank": rank, "mainsnak": { "datavalue": { "value": { "id": id } } }, "qualifiers": qualifiers });
        let claims = json!({ "P527": [
            member("normal", "Q1", json!({ "P580": time("+2010-00-00T00:00:00Z"), "P582": time("+2015-00-00T00:00:00Z") })),
            member("preferred", "Q2", json!({ "P580": time("+2010-00-00T00:00:00Z") })),
            member("deprecated", "Q3", json!({})),
            member("normal", "Q4", json!({})),
        ] });
        assert!(["Q1", "Q2", "Q4"].iter().all(|id| fact_items(&claims).contains(&id.to_string())));
        let labels = HashMap::from([("Q1".to_string(), "Zayn Malik".to_string()), ("Q2".to_string(), "Harry Styles".to_string()), ("Q3".to_string(), "Deprecated".to_string())]);
        let profile = from_claims("Q0", None, "Band", None, &claims, &labels);
        let members: Vec<(&str, Option<i64>, Option<i64>)> = profile.members.iter().map(|member| (member.name.as_str(), member.start, member.end)).collect();
        assert_eq!(members, [("Zayn Malik", Some(2010), Some(2015)), ("Harry Styles", Some(2010), None)]);
    }

    #[test]
    fn commons_thumbnails() {
        assert_eq!(
            commons_thumbnail("Zayn Wiki (cropped).jpg", 250).as_deref(),
            Some("https://upload.wikimedia.org/wikipedia/commons/thumb/1/10/Zayn_Wiki_(cropped).jpg/250px-Zayn_Wiki_(cropped).jpg")
        );
        assert!(commons_thumbnail("Logo.svg", 250).is_some_and(|url| url.ends_with("/250px-Logo.svg.png")));
        assert!(commons_thumbnail("", 250).is_none());
    }

    #[test]
    fn only_universities_are_kept() {
        let school = |id: &str| json!({ "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": id } } } });
        let mut claims = json!({ "P69": [school("Q1"), school("Q2"), school("Q3")] });
        only_universities(&mut claims, &HashSet::from(["Q1".to_string(), "Q3".to_string()]));
        assert_eq!(schools(&claims), ["Q1", "Q3"]);
    }

    #[test]
    fn spouses_with_when() {
        let time = |time: &str, precision: u64| json!([{ "datavalue": { "value": { "time": time, "precision": precision } } }]);
        let claims = json!({ "P26": [
            { "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": "Q1" } } },
              "qualifiers": { "P580": time("+1952-04-19T00:00:00Z", 11), "P582": time("+2004-07-29T00:00:00Z", 11) } },
            { "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": "Q2" } } }, "qualifiers": { "P580": time("+2006-00-00T00:00:00Z", 9) } },
            // Unknown, and without a label.
            { "rank": "normal", "mainsnak": { "snaktype": "somevalue" } },
            { "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": "Q3" } } } },
        ] });
        assert_eq!(fact_items(&claims), ["Q1", "Q2", "Q3"]);
        let labels = HashMap::from([("Q1".to_string(), "Susan Thompson Buffett".to_string()), ("Q2".to_string(), "Astrid Menks".to_string())]);
        let spouse = |name: &str, start: Option<&str>, end: Option<&str>| Spouse { name: name.to_string(), start: start.map(str::to_string), end: end.map(str::to_string) };
        assert_eq!(spouses(&claims, &labels), [
            spouse("Susan Thompson Buffett", Some("April 19, 1952"), Some("July 29, 2004")),
            spouse("Astrid Menks", Some("2006"), None),
        ]);
    }

    #[test]
    fn children_and_their_ages() {
        let child = |id: &str| json!({ "rank": "normal", "mainsnak": { "datavalue": { "value": { "id": id } } } });
        let claims = json!({ "P40": [child("Q1"), child("Q2"), child("Q3")], "P25": [child("Q5")], "P22": [child("Q4")] });
        assert_eq!(fact_items(&claims), ["Q1", "Q2", "Q3", "Q4", "Q5"]);
        let labels = HashMap::from([
            ("Q1".to_string(), "Alive".to_string()), ("Q2".to_string(), "Dead".to_string()),
            ("Q4".to_string(), "Father".to_string()), ("Q5".to_string(), "Mother".to_string()),
        ]);
        let mut profile = from_claims("Q0", None, "Someone", None, &claims, &labels);
        assert_eq!(profile.parents.iter().map(|parent| parent.name.as_str()).collect::<Vec<_>>(), ["Father", "Mother"]);
        assert_eq!(profile.children.iter().map(|child| child.name.as_str()).collect::<Vec<_>>(), ["Alive", "Dead"]);

        profile.children[0].born = day(1958, 7, 30).timestamp();
        (profile.children[1].born, profile.children[1].died, profile.children[1].dead) = (day(1953, 1, 1).timestamp(), day(2020, 6, 1).timestamp(), true);
        profile.children.insert(0, Child { id: "Q6".to_string(), name: "Undated".to_string(), born: None, died: None, dead: false, age: None });
        // Eldest first, undated last; no age for the one who died.
        let children: Vec<(String, Option<String>)> = profile.with_age(day(2026, 12, 3)).children.into_iter().map(|child| (child.name, child.age)).collect();
        assert_eq!(children, [("Dead".to_string(), None), ("Alive".to_string(), Some("age 68".to_string())), ("Undated".to_string(), None)]);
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

        let malia = fetch("malia obama", "malia obama").await.unwrap().expect("a profile without an article");
        println!("{malia:#?}");
        assert_eq!((malia.title.as_str(), malia.extract.as_deref(), malia.url.as_str()), ("Malia Obama", None, "https://www.wikidata.org/wiki/Q15070044"));
        assert!(!malia.facts.is_empty());
        assert_eq!(malia.parents.iter().map(|parent| parent.name.as_str()).collect::<Vec<_>>(), ["Barack Obama", "Michelle Obama"]);

        let luxon = fetch("christopher luxon", "christopher luxon").await.unwrap().expect("a profile");
        println!("{:?}", luxon.facts);
        let fact = |profile: &Profile, label: &str| profile.facts.iter().find(|fact| fact.label == label).map(|fact| fact.value.clone());
        assert!(fact(&luxon, "Political party").is_some_and(|party| party.contains("National")));
        assert!(fact(&luxon, "Positions held").is_some_and(|positions| positions.contains("Prime Minister of New Zealand")));
        assert!(fact(&luxon, "Vice President").is_none());
        let one_direction = fetch("one direction", "one direction").await.unwrap().expect("a profile");
        assert_eq!(fact(&one_direction, "Years active").as_deref(), Some("2010 – 2016"));
        let aespa = fetch("aespa", "aespa").await.unwrap().expect("a profile");
        let names: Vec<&str> = aespa.members.iter().map(|member| member.name.as_str()).collect();
        assert_eq!(names, ["Karina", "Giselle", "Winter", "Ning Ning"]);
        let zayn = one_direction.members.iter().find(|member| member.name == "Zayn Malik").expect("Zayn in One Direction");
        println!("{:?}", one_direction.members);
        assert_eq!((zayn.start, zayn.end), (Some(2010), Some(2015)));
        assert!(zayn.image.as_deref().is_some_and(|image| image.starts_with("https://upload.wikimedia.org/wikipedia/commons/thumb/")));
        let obama = fetch("barack obama", "barack obama").await.unwrap().expect("a profile");
        assert_eq!(fact(&obama, "Vice President").as_deref(), Some("Joe Biden"));
        assert_eq!(obama.facts.iter().find(|fact| fact.label == "Vice President").map(|fact| fact.links.iter().map(|link| link.name.clone()).collect::<Vec<_>>()), Some(vec!["Joe Biden".to_string()]));
        // His universities, most recent first, and not Punahou School.
        assert_eq!(fact(&obama, "Education").as_deref(), Some("Harvard Law School, Harvard University, Columbia University, Occidental College"));
        assert_eq!(fact(&luxon, "Education").as_deref(), Some("University of Canterbury"));

        let buffett = fetch("warren buffett", "warren buffett").await.unwrap().expect("a profile");
        println!("{:?} born {:?} died {:?}", buffett.facts, buffett.born, buffett.died);
        assert_eq!(buffett.born, Some(-1241481600000));
        println!("{:?}", buffett.spouses);
        let spouse = buffett.spouses.iter().find(|spouse| spouse.name == "Susan Buffett").expect("his first wife");
        assert!(spouse.start.as_deref().is_some_and(|start| start.contains("1952")) && spouse.end.is_some());

        let Ok((content_type, bytes)) = image(profile.image.as_deref().expect("an image")).await else { panic!("no image") };
        println!("image: {content_type}, {} bytes", bytes.len());
        assert!(content_type.starts_with("image/") && !bytes.is_empty());
        assert!(matches!(image("https://en.wikipedia.org/wiki/Kendrick_Lamar").await, Err(ImageError::NotAllowed(_))));
    }
}
