// Profiles (globals/wikipedia.rs) imported from a Wikidata dump, for instances with the room to store one for every
// person and group, and kept up to date from the APIs. Turned on with:
//
//   [profiles]
//   import = true
//
// `lighthouse profiles import <dump>` reads a Wikidata JSON dump (latest-all.json.gz from
// https://dumps.wikimedia.org/wikidatawiki/entities/), keeps the items that are a human or a kind of one of
// wikipedia::GROUP_CLASSES and are on at least one Wikimedia project, and makes each one a document in the
// `lighthouse-profiles-imported` index (its id the item's) with:
//
//   names      every English (and multilingual) label and alias, pseudonym (P742), nickname (P1449) and birth name
//              (P1477), and its article's title without a "(disambiguator)", normalised the way searches are. Searches
//              are matched against these, so "rosie" finds Rosé, which Wikidata's search doesn't (it's a pseudonym,
//              not an alias).
//   title      its English Wikipedia article, if it has one of its own (not a redirect to a section of another)
//   sitelinks  how many Wikipedia (and sister project) articles it has: when several share a name, the one with the
//              most wins
//   profile    its profile, from the dump: the facts (labelled from the Wikidata API, which the dump doesn't give
//              names for) and Wikidata's description, but not the first sentences or image, which only Wikipedia has.
//              Its children's birth (and death) dates come from their own items, for the ones imported (with an English
//              article), so they're added once the whole dump has been read.
//
// A search asks this index first (profile() below), and Wikidata's and Wikipedia's search when it has no one by that
// name. An imported profile with an English article gets its first sentences and image from Wikipedia's summary the
// first time it's shown (ones without one don't have those), a group its members' images likewise, and
// is rebuilt from the APIs (as a looked-up one is) once it's older than cache_hours. Importing again replaces the
// index's contents: items the new dump doesn't have are deleted at the end.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::BufRead;
use std::marker::PhantomData;
use std::time::Duration;

use opensearch::indices::{IndicesCreateParts, IndicesExistsParts};
use opensearch::{BulkOperation, BulkParts, DeleteByQueryParts, SearchParts, UpdateByQueryParts, UpdateParts};
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use url::Url;

use crate::global::now_ms;
use crate::globals::wikipedia::{self, normalise, values, without_disambiguator, Child, Profile, GROUP_CLASSES, HUMAN};
use crate::{CONFIG_VALUE, ES};

pub const INDEX: &str = "lighthouse-profiles-imported";
const BATCH: usize = 500;
// Longer names are nobody's search (wikipedia.rs doesn't look up searches over 100 characters).
const MAX_NAME_LEN: usize = 100;
const INSTANCE_OF: &str = "P31";
// Names that aren't labels or aliases.
const NAME_PROPERTIES: [&str; 3] = ["P742", "P1449", "P1477"];
const LOOKUP_ATTEMPTS: u32 = 5;

pub fn enabled() -> bool {
    CONFIG_VALUE.profiles.as_ref().is_some_and(|profiles| profiles.import)
}

/// The imported profile for a search (normalised): None if no one imported has that name, Some(None) if someone does
/// but their article isn't a person's or group's any more. Fills it in from Wikipedia the first time, and rebuilds it
/// once it's older than cache_hours. If Wikipedia can't be reached, it's served as it is.
pub async fn profile(key: &str) -> Result<Option<Option<Profile>>, String> {
    let response = ES.search(SearchParts::Index(&[INDEX]))
        .body(json!({
            "size": 1,
            "query": { "term": { "names": key } },
            "sort": [{ "sitelinks": "desc" }]
        }))
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    // Never imported.
    if status.as_u16() == 404 {
        return Ok(None);
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't search {INDEX} ({status}): {body}"));
    }
    let hit = &body["hits"]["hits"][0];
    let Some(id) = hit["_id"].as_str() else { return Ok(None) };
    let source = &hit["_source"];
    // Their English article, if they have one of their own.
    let title = source["title"].as_str();

    // One that doesn't parse (an older shape) is rebuilt.
    let stored = serde_json::from_value::<Option<Profile>>(source["profile"].clone());
    let fetched = source["fetched"].as_i64().unwrap_or(0);
    let expired = Duration::from_millis((now_ms() - fetched).max(0) as u64) >= wikipedia::cache_for();

    match stored {
        Ok(stored) if !expired && source["filled"].as_bool() == Some(true) => Ok(Some(stored)),
        // Not filled in yet: its article's first sentences and image, and its members' images.
        Ok(Some(stored)) if !expired => match fill(stored.clone(), title, id).await {
            Ok(filled) => {
                save(id, json!({ "profile": filled, "filled": true })).await;
                Ok(Some(Some(filled)))
            }
            Err(e) => {
                log::warn!("imported profiles: couldn't fill in {id}: {e}");
                Ok(Some(Some(stored)))
            }
        },
        // Expired, or nothing to fill in.
        stored => match wikipedia::item_profile(id).await {
            Ok(fresh) => {
                save(id, json!({ "profile": fresh, "filled": true, "fetched": now_ms() })).await;
                Ok(Some(fresh))
            }
            Err(e) => {
                log::warn!("imported profiles: couldn't refresh {id}: {e}");
                Ok(Some(stored.ok().flatten()))
            }
        },
    }
}

async fn fill(mut profile: Profile, title: Option<&str>, id: &str) -> Result<Profile, String> {
    wikipedia::add_member_images(&mut profile.members).await?;
    let Some(title) = title else { return Ok(profile) };
    // An article that isn't theirs any more: they keep the profile from Wikidata.
    Ok(wikipedia::fill(profile.clone(), title, id).await?.unwrap_or_else(|| wikipedia::without_article(profile, id)))
}

async fn save(id: &str, fields: Value) {
    let result = ES.update(UpdateParts::IndexId(INDEX, id)).body(json!({ "doc": fields })).send().await;
    match result {
        Ok(response) if response.status_code().is_success() => {}
        Ok(response) => log::warn!("imported profiles: couldn't save {id} ({})", response.status_code()),
        Err(e) => log::warn!("imported profiles: couldn't save {id}: {e}"),
    }
}

/// Marks the imported profiles for a search (normalised), or every one, as expired, so they're rebuilt from the APIs
/// when next shown. How many there were.
pub async fn expire(key: Option<&str>) -> Result<u64, String> {
    let query = match key {
        Some(key) => json!({ "term": { "names": key } }),
        None => json!({ "match_all": {} }),
    };
    let response = ES.update_by_query(UpdateByQueryParts::Index(&[INDEX]))
        .body(json!({ "query": query, "script": { "source": "ctx._source.fetched = 0", "lang": "painless" } }))
        .refresh(true)
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if status.as_u16() == 404 {
        return Ok(0);
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't expire profiles in {INDEX} ({status}): {body}"));
    }
    Ok(body["updated"].as_u64().unwrap_or(0))
}

// --- importing ------------------------------------------------------------

pub struct Imported {
    pub read: u64,
    pub kept: u64,
    pub removed: u64,
}

// Who was born and died when, and whose children they are, to add children's lifetimes after the whole dump is read.
#[derive(Default)]
struct Families {
    // Every imported item's lifetime, if Wikidata has its birth day or says it died.
    lives: HashMap<String, (Option<i64>, Option<i64>, bool)>,
    // Every imported item with children, and them.
    parents: Vec<(String, Vec<Child>)>,
}

/// Reads a Wikidata JSON dump (one item per line) into the index, printing progress every million items. Blocks on
/// reading `dump`, so it's for the CLI.
pub async fn import(dump: impl BufRead) -> Result<Imported, String> {
    let started = now_ms();
    let classes = group_classes().await?;
    ensure_index().await?;

    let mut imported = Imported { read: 0, kept: 0, removed: 0 };
    let mut labels = Labels::default();
    let mut universities = Universities::default();
    let mut families = Families::default();
    let mut batch: Vec<Item> = Vec::with_capacity(BATCH);
    for line in dump.lines() {
        let line = line.map_err(|e| format!("couldn't read the dump: {e}"))?;
        let line = line.trim().trim_end_matches(',');
        // The dump is one JSON array, "[" and "]" on lines of their own.
        if line.is_empty() || line == "[" || line == "]" {
            continue;
        }
        imported.read += 1;
        if imported.read % 1_000_000 == 0 {
            eprintln!("{}M items read, {} kept", imported.read / 1_000_000, imported.kept);
        }
        // Most items (papers, genes, stars, ...) aren't on any Wikimedia project: skip them without parsing.
        if !line.contains("\"site\":\"") {
            continue;
        }
        let entity: Entity = match serde_json::from_str(line) {
            Ok(entity) => entity,
            Err(e) => {
                log::warn!("skipping an item that doesn't parse: {e}");
                continue;
            }
        };
        let Some(item) = Item::of(entity, &classes) else { continue };
        imported.kept += 1;
        batch.push(item);
        if batch.len() == BATCH {
            write(std::mem::take(&mut batch), &mut labels, &mut universities, &mut families, started).await?;
        }
    }
    if !batch.is_empty() {
        write(batch, &mut labels, &mut universities, &mut families, started).await?;
    }
    add_children_lives(families).await?;

    imported.removed = remove_older_than(started).await?;
    Ok(imported)
}

// Every class that's a kind of one of GROUP_CLASSES (girl group, basketball team, ...), and those.
async fn group_classes() -> Result<HashSet<String>, String> {
    let roots: Vec<String> = GROUP_CLASSES.iter().map(|id| format!("wd:{id}")).collect();
    let sparql = format!("SELECT DISTINCT ?class WHERE {{ VALUES ?root {{ {} }} ?class wdt:P279* ?root . }}", roots.join(" "));
    let url = Url::parse_with_params("https://query.wikidata.org/sparql", &[("query", sparql.as_str()), ("format", "json")]).unwrap();
    let response = wikipedia::get_json(url).await?;
    let classes: HashSet<String> = response["results"]["bindings"].as_array().into_iter().flatten()
        .filter_map(|binding| binding["class"]["value"].as_str())
        .filter_map(|uri| uri.rsplit('/').next())
        .map(str::to_string)
        .collect();
    if classes.is_empty() {
        return Err("the Wikidata Query Service didn't list the group classes".to_string());
    }
    Ok(classes)
}

async fn ensure_index() -> Result<(), String> {
    let exists = ES.indices().exists(IndicesExistsParts::Index(&[INDEX])).send().await.map_err(|e| e.to_string())?.status_code();
    if exists.is_success() {
        return Ok(());
    }
    // Only a 404 means it's missing: anything else (e.g. a 403 for a user without indices:admin/get) isn't a reason
    // to try creating it.
    if exists.as_u16() != 404 {
        return Err(format!("couldn't check the {INDEX} index exists ({exists})"));
    }
    let response = ES.indices().create(IndicesCreateParts::Index(INDEX))
        .body(json!({
            "mappings": {
                "dynamic": false,
                "properties": {
                    "names": { "type": "keyword" },
                    "title": { "type": "keyword", "index": false },
                    "sitelinks": { "type": "integer" },
                    "profile": { "type": "object", "enabled": false },
                    "filled": { "type": "boolean" },
                    "fetched": { "type": "long" },
                    "imported": { "type": "long" }
                }
            }
        }))
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(format!("couldn't create the {INDEX} index ({status}): {body}"));
    }
    Ok(())
}

// The English labels of the items facts name, looked up as they're first needed. Places and occupations repeat a lot,
// so most batches need few.
#[derive(Default)]
struct Labels {
    known: HashMap<String, String>,
    asked: HashSet<String>,
}

impl Labels {
    async fn fetch(&mut self, items: &[Item]) -> Result<(), String> {
        let mut missing: Vec<String> = items.iter()
            .flat_map(|item| wikipedia::fact_items(&item.claims))
            .filter(|id| !self.asked.contains(id))
            .collect();
        missing.sort();
        missing.dedup();
        if missing.is_empty() {
            return Ok(());
        }
        let found = retrying("labels", || wikipedia::labels(&missing)).await?;
        self.known.extend(found);
        self.asked.extend(missing);
        Ok(())
    }
}

// Which of the schools people went to are universities, looked up as they're first needed, like Labels.
#[derive(Default)]
struct Universities {
    known: HashSet<String>,
    asked: HashSet<String>,
}

impl Universities {
    // Leaves only the universities among each item's schools.
    async fn keep(&mut self, items: &mut [Item]) -> Result<(), String> {
        let mut missing: Vec<String> = items.iter()
            .flat_map(|item| wikipedia::schools(&item.claims))
            .filter(|id| !self.asked.contains(id))
            .collect();
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            let found = retrying("universities", || wikipedia::universities(&missing)).await?;
            self.known.extend(found);
            self.asked.extend(missing);
        }
        for item in items {
            wikipedia::only_universities(&mut item.claims, &self.known);
        }
        Ok(())
    }
}

// A long import shouldn't fail on one throttled request.
async fn retrying<T, F: std::future::Future<Output = Result<T, String>>>(what: &str, mut lookup: impl FnMut() -> F) -> Result<T, String> {
    let mut attempt = 0;
    loop {
        match lookup().await {
            Ok(found) => return Ok(found),
            Err(e) if attempt + 1 < LOOKUP_ATTEMPTS => {
                attempt += 1;
                log::warn!("couldn't fetch {what} (attempt {attempt}): {e}");
                tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn write(mut items: Vec<Item>, labels: &mut Labels, universities: &mut Universities, families: &mut Families, imported: i64) -> Result<(), String> {
    universities.keep(&mut items).await?;
    labels.fetch(&items).await?;
    let operations: Vec<BulkOperation<Value>> = items.into_iter()
        .map(|item| {
            let profile = wikipedia::from_claims(&item.id, item.title.as_deref(), &item.name, item.description, &item.claims, &labels.known);
            let life = wikipedia::lifetime(&item.claims);
            if life.0.is_some() || life.2 {
                families.lives.insert(item.id.clone(), life);
            }
            if !profile.children.is_empty() {
                families.parents.push((item.id.clone(), profile.children.clone()));
            }
            BulkOperation::index(json!({
                "names": item.names,
                "title": item.title,
                "sitelinks": item.sitelinks,
                "profile": profile,
                // Only an English article (or members' images) has more to fill in.
                "filled": item.title.is_none() && profile.members.is_empty(),
                "fetched": imported,
                "imported": imported,
            })).id(item.id).into()
        })
        .collect();

    send(operations).await
}

// Adds the lifetimes of imported children to their parents' profiles.
async fn add_children_lives(families: Families) -> Result<(), String> {
    let mut operations: Vec<BulkOperation<Value>> = Vec::new();
    for (parent, mut children) in families.parents {
        let mut known = false;
        for child in &mut children {
            if let Some(&life) = families.lives.get(&child.id) {
                (child.born, child.died, child.dead) = life;
                known = true;
            }
        }
        if known {
            operations.push(BulkOperation::update(parent, json!({ "doc": { "profile": { "children": children } } })).into());
        }
        if operations.len() == BATCH {
            send(std::mem::take(&mut operations)).await?;
        }
    }
    if !operations.is_empty() {
        send(operations).await?;
    }
    Ok(())
}

async fn send(operations: Vec<BulkOperation<Value>>) -> Result<(), String> {
    let response = ES.bulk(BulkParts::Index(INDEX)).body(operations).send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't write to {INDEX} ({status}): {body}"));
    }
    if body["errors"].as_bool() == Some(true) {
        let error = body["items"].as_array().into_iter().flatten()
            .find_map(|item| item["index"].get("error").or_else(|| item["update"].get("error")))
            .map(Value::to_string)
            .unwrap_or_default();
        return Err(format!("couldn't write to {INDEX}: {error}"));
    }
    Ok(())
}

// Deletes the items an earlier import wrote that this one didn't. How many.
async fn remove_older_than(started: i64) -> Result<u64, String> {
    let response = ES.delete_by_query(DeleteByQueryParts::Index(&[INDEX]))
        .body(json!({ "query": { "range": { "imported": { "lt": started } } } }))
        .refresh(true)
        .send().await.map_err(|e| e.to_string())?;
    let status = response.status_code();
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("couldn't remove old items from {INDEX} ({status}): {body}"));
    }
    Ok(body["deleted"].as_u64().unwrap_or(0))
}

// --- dump items -----------------------------------------------------------

// The parts of a dump item this reads. Everything else (most of every item) is skipped without being kept.
#[derive(Deserialize)]
struct Entity {
    id: String,
    #[serde(default)]
    labels: Kept<English>,
    #[serde(default)]
    descriptions: Kept<English>,
    #[serde(default)]
    aliases: Kept<English>,
    #[serde(default)]
    claims: Kept<Claims>,
    #[serde(default)]
    sitelinks: Kept<EnglishWikipedia>,
}

// Which keys of an object Kept keeps.
trait Keep {
    fn keep(key: &str) -> bool;
}

struct English;
impl Keep for English {
    fn keep(key: &str) -> bool {
        key == "en" || key == "mul"
    }
}

struct Claims;
impl Keep for Claims {
    fn keep(key: &str) -> bool {
        key == INSTANCE_OF || NAME_PROPERTIES.contains(&key) || wikipedia::fact_properties().any(|property| property == key)
    }
}

struct EnglishWikipedia;
impl Keep for EnglishWikipedia {
    fn keep(key: &str) -> bool {
        key == "enwiki"
    }
}

// An object's values for the keys K keeps, and how many keys it had. The dump writes empty objects as [].
struct Kept<K> {
    values: Map<String, Value>,
    count: usize,
    keep: PhantomData<K>,
}

impl<K> Default for Kept<K> {
    fn default() -> Self {
        Kept { values: Map::new(), count: 0, keep: PhantomData }
    }
}

impl<'de, K: Keep> Deserialize<'de> for Kept<K> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeptVisitor<K>(PhantomData<K>);
        impl<'de, K: Keep> Visitor<'de> for KeptVisitor<K> {
            type Value = Kept<K>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Kept<K>, A::Error> {
                let mut kept = Kept::default();
                while let Some(key) = map.next_key::<String>()? {
                    kept.count += 1;
                    if K::keep(&key) {
                        kept.values.insert(key, map.next_value()?);
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(kept)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Kept<K>, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Kept::default())
            }
        }
        deserializer.deserialize_any(KeptVisitor(PhantomData))
    }
}

// A person or group with an English article, as it's imported.
struct Item {
    id: String,
    // Their English Wikipedia article, if they have one of their own.
    title: Option<String>,
    name: String,
    names: Vec<String>,
    sitelinks: usize,
    description: Option<String>,
    claims: Value,
}

impl Item {
    fn of(entity: Entity, classes: &HashSet<String>) -> Option<Item> {
        // Items on no Wikimedia project at all are mostly authors of papers, not people anyone searches for. They're
        // still found through the API, if someone does.
        if entity.sitelinks.count == 0 {
            return None;
        }
        let title = entity.sitelinks.values.get("enwiki").and_then(wikipedia::article_title);
        let claims = Value::Object(entity.claims.values);
        // Every statement, whatever its rank, as wikipedia::is_person_or_group does.
        let wanted = claims[INSTANCE_OF].as_array().into_iter().flatten()
            .filter_map(|statement| statement["mainsnak"]["datavalue"]["value"]["id"].as_str())
            .any(|class| class == HUMAN || classes.contains(class));
        if !wanted {
            return None;
        }

        let name = wikipedia::english(&Value::Object(entity.labels.values.clone()))
            .or_else(|| title.as_deref().map(|title| without_disambiguator(title).to_string()))?;
        let english = |kept: &Kept<English>| -> Vec<Value> { ["en", "mul"].iter().filter_map(|language| kept.values.get(*language).cloned()).collect() };
        let labels = english(&entity.labels);
        let aliases: Vec<Value> = english(&entity.aliases).into_iter().flat_map(|aliases| aliases.as_array().cloned().unwrap_or_default()).collect();
        let mut names: Vec<String> = title.iter().map(|title| without_disambiguator(title).to_string())
            .chain(labels.iter().chain(&aliases).filter_map(|text| text["value"].as_str()).map(str::to_string))
            // Strings, or monolingual text.
            .chain(NAME_PROPERTIES.iter().flat_map(|property| values(&claims, property))
                .filter_map(|value| value.as_str().or_else(|| value["text"].as_str()))
                .map(str::to_string))
            .filter(|name| name.chars().count() <= MAX_NAME_LEN)
            .map(|name| normalise(&name))
            .filter(|name| !name.is_empty())
            .collect();
        names.sort();
        names.dedup();

        Some(Item {
            id: entity.id,
            title,
            name,
            names,
            sitelinks: entity.sitelinks.count,
            description: entity.descriptions.values.get("en").and_then(|text| text["value"].as_str()).map(str::to_string),
            claims,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(json: &str) -> Entity {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn people_with_articles_are_kept_with_every_name() {
        let rose = entity(r#"{"id":"Q27655344","type":"item",
            "labels":{"en":{"language":"en","value":"Rosé"},"ko":{"language":"ko","value":"로제"}},
            "descriptions":{"en":{"language":"en","value":"South Korean singer"}},
            "aliases":{"en":[{"language":"en","value":"Park Chae-young"}],"mul":[{"language":"mul","value":"Roseanne Park"}]},
            "claims":{
                "P31":[{"mainsnak":{"snaktype":"value","datavalue":{"value":{"entity-type":"item","id":"Q5"},"type":"wikibase-entityid"}},"rank":"normal"}],
                "P742":[{"mainsnak":{"datavalue":{"value":"Rosie","type":"string"}},"rank":"normal"},
                        {"mainsnak":{"datavalue":{"value":"Rosa","type":"string"}},"rank":"deprecated"}],
                "P1477":[{"mainsnak":{"datavalue":{"value":{"text":"Roseanne Park","language":"en"},"type":"monolingualtext"}},"rank":"normal"}],
                "P569":[{"mainsnak":{"datavalue":{"value":{"time":"+1997-02-11T00:00:00Z","precision":11}}},"rank":"normal"}],
                "P106":[{"mainsnak":{"datavalue":{"value":{"id":"Q177220"}}},"rank":"normal"}],
                "P18":[{"mainsnak":{"datavalue":{"value":"Rosé.jpg"}},"rank":"normal"}]
            },
            "sitelinks":{"enwiki":{"site":"enwiki","title":"Rosé (singer)","badges":[]},"kowiki":{"site":"kowiki","title":"로제","badges":[]}}}"#);
        let item = Item::of(rose, &HashSet::new()).unwrap();
        assert_eq!(item.id, "Q27655344");
        assert_eq!(item.title.as_deref(), Some("Rosé (singer)"));
        assert_eq!(item.name, "Rosé");
        assert_eq!(item.sitelinks, 2);
        assert_eq!(item.description.as_deref(), Some("South Korean singer"));
        // Not Korean labels (only English and multilingual ones), nor deprecated names.
        assert_eq!(item.names, ["park chae young", "roseanne park", "rosie", "rosé"]);
        // Only the claims names and facts come from.
        assert!(item.claims.get("P18").is_none());

        let labels = HashMap::from([("Q177220".to_string(), "singer".to_string())]);
        let profile = wikipedia::from_claims(&item.id, item.title.as_deref(), &item.name, item.description, &item.claims, &labels);
        assert_eq!(profile.title, "Rosé");
        assert_eq!(profile.url, "https://en.wikipedia.org/wiki/Ros%C3%A9_(singer)");
        assert_eq!(profile.born, Some(855619200000));
        let facts: Vec<(&str, &str)> = profile.facts.iter().map(|fact| (fact.label.as_str(), fact.value.as_str())).collect();
        assert_eq!(facts, [("Born", "February 11, 1997")]);
    }

    #[test]
    fn groups_are_kept_by_class() {
        let band = r#"{"id":"Q1","claims":{"P31":[{"mainsnak":{"datavalue":{"value":{"id":"Q1"}}},"rank":"normal"}]},
            "labels":[],"aliases":[],"sitelinks":{"enwiki":{"title":"A Band"}}}"#;
        assert!(Item::of(entity(band), &HashSet::new()).is_none());
        assert_eq!(Item::of(entity(band), &HashSet::from(["Q1".to_string()])).unwrap().names, ["a band"]);
    }

    #[test]
    fn others_are_skipped() {
        let company = r#"{"id":"Q2","claims":{"P31":[{"mainsnak":{"datavalue":{"value":{"id":"Q4830453"}}},"rank":"normal"}]},
            "sitelinks":{"enwiki":{"title":"Discord"}}}"#;
        assert!(Item::of(entity(company), &HashSet::new()).is_none());
        let on_no_project = r#"{"id":"Q3","claims":{"P31":[{"mainsnak":{"datavalue":{"value":{"id":"Q5"}}},"rank":"normal"}]},
            "labels":{"en":{"value":"An Author"}},"sitelinks":[]}"#;
        assert!(Item::of(entity(on_no_project), &HashSet::new()).is_none());
    }

    #[test]
    fn people_without_an_english_article_are_kept_without_one() {
        // Their English sitelink is a redirect to a section of another article.
        let malia = r#"{"id":"Q15070044","claims":{"P31":[{"mainsnak":{"datavalue":{"value":{"id":"Q5"}}},"rank":"normal"}]},
            "labels":{"en":{"value":"Malia Obama"}},
            "sitelinks":{"enwiki":{"title":"Malia Obama","badges":["Q70894304"]},"frwiki":{"title":"Malia Obama","badges":[]}}}"#;
        let item = Item::of(entity(malia), &HashSet::new()).unwrap();
        assert_eq!((item.title, item.name.as_str(), item.names), (None, "Malia Obama", vec!["malia obama".to_string()]));
    }
}

// Against real Wikidata items, which are in the dump's format: lighthouse_config="" cargo test profile_import -- --ignored --nocapture
#[cfg(test)]
mod live_tests {
    use super::*;

    async fn item(id: &str, classes: &HashSet<String>) -> Option<Item> {
        let url = Url::parse(&format!("https://www.wikidata.org/wiki/Special:EntityData/{id}.json")).unwrap();
        let line = wikipedia::get_json(url).await.unwrap()["entities"][id].to_string();
        Item::of(serde_json::from_str(&line).unwrap(), classes)
    }

    #[tokio::test]
    #[ignore]
    async fn imports_real_items() {
        let classes = group_classes().await.unwrap();
        let rose = item("Q27655344", &classes).await.unwrap();
        println!("{:?} {} {:?}", rose.names, rose.sitelinks, rose.description);
        assert!(rose.names.iter().any(|name| name == "rosie"));

        let mut labels = Labels::default();
        labels.fetch(std::slice::from_ref(&rose)).await.unwrap();
        let profile = wikipedia::from_claims(&rose.id, rose.title.as_deref(), &rose.name, rose.description.clone(), &rose.claims, &labels.known);
        println!("{profile:#?}");
        assert!(profile.facts.iter().any(|fact| fact.label == "Born"));
        let filled = wikipedia::fill(profile, rose.title.as_deref().unwrap(), &rose.id).await.unwrap().unwrap();
        assert!(filled.extract.is_some() && filled.image.is_some());

        // An imported profile whose article became a redirect isn't filled in with the article it redirects to.
        let malia = wikipedia::from_claims("Q15070044", Some("Malia Obama"), "Malia Obama", None, &json!({}), &HashMap::new());
        assert!(wikipedia::fill(malia, "Malia Obama", "Q15070044").await.unwrap().is_none());
        // Kept, without an article.
        assert_eq!(item("Q15070044", &classes).await.unwrap().title, None);

        // LE SSERAFIM (a girl group) is kept; Discord (software) isn't.
        assert!(item("Q111381707", &classes).await.is_some());
        assert!(item("Q22907849", &classes).await.is_none());
    }
}
