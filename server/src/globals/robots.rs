// robots.txt (RFC 9309) and Cloudflare's Content Signals, checked before a URL is crawled.
//
// A site's robots.txt is fetched once and cached. Its rules for our user agent decide whether a URL may be crawled:
// the group naming our product token (the start of [crawl] user_agent, default "LighthouseBot"), otherwise the `*`
// group; the longest matching Allow/Disallow pattern wins, and Allow wins a tie.
//
// Content Signals (https://blog.cloudflare.com/content-signals-policy/) add lines like
//
//   User-Agent: *
//   Content-Signal: search=yes, ai-train=no
//
// A Content-Signal line belongs to the group it's in, like a rule; one before any group applies to every agent.
// Lighthouse builds a search index, so when the applicable Content-Signal doesn't say search=yes (search=no, or a
// signal line without search), the site isn't crawled. A robots.txt without Content-Signal expresses no preference,
// so only its rules apply, unless [crawl] require_search_signal is set, which only crawls sites saying search=yes.
//
// Fetching follows RFC 9309: a 4xx means there are no restrictions; a 5xx, 429 or network error means the site
// can't be crawled for now (the URL waits and is tried again later). A fetched robots.txt is cached in OpenSearch
// (globals/sites.rs) for [crawl] robots_cache_hours (default 24), shared by every server and kept across restarts,
// with a copy in memory so OpenSearch isn't asked for every URL either.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use serde_json::json;
use url::Url;

use crate::global::now_ms;
use crate::CONFIG_VALUE;

const DEFAULT_PRODUCT_TOKEN: &str = "LighthouseBot";
const DEFAULT_USER_AGENT: &str = "LighthouseBot/1.0";
// RFC 9309: crawlers must parse at least 500 KiB.
const MAX_ROBOTS_BYTES: usize = 500 * 1024;
const DEFAULT_CACHE_HOURS: u64 = 24;
const RETRY_UNREACHABLE_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Allowed,
    // Why not, for logs and the CLI.
    Disallowed(String),
    // robots.txt couldn't be fetched (server error or network); try again later.
    Unreachable(String),
}

#[derive(Debug, Default)]
pub struct Robots {
    groups: Vec<Group>,
    // Content-Signal lines before any group.
    global_signals: Option<HashMap<String, String>>,
    // Sitemap lines (they apply to the whole file, not a group).
    pub sitemaps: Vec<String>,
}

#[derive(Debug, Default)]
struct Group {
    agents: Vec<String>,
    rules: Vec<Rule>,
    signals: Option<HashMap<String, String>>,
}

#[derive(Debug)]
struct Rule {
    allow: bool,
    pattern: String,
}

pub fn parse(text: &str) -> Robots {
    let mut robots = Robots::default();
    // Whether the last record was a user-agent line: consecutive ones share a group, and one after anything else
    // starts a new group.
    let mut in_agents = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once(':') else { continue };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        match key.as_str() {
            "user-agent" => {
                if !in_agents {
                    robots.groups.push(Group::default());
                }
                in_agents = true;
                robots.groups.last_mut().unwrap().agents.push(value.to_string());
            }
            "allow" | "disallow" => {
                in_agents = false;
                // An empty Disallow allows everything, which is the same as no rule.
                if let (Some(group), false) = (robots.groups.last_mut(), value.is_empty()) {
                    group.rules.push(Rule { allow: key == "allow", pattern: value.to_string() });
                }
            }
            "content-signal" => {
                in_agents = false;
                let signals = parse_signals(value);
                let target = match robots.groups.last_mut() {
                    Some(group) => &mut group.signals,
                    None => &mut robots.global_signals,
                };
                target.get_or_insert_with(HashMap::new).extend(signals);
            }
            "sitemap" if !value.is_empty() => robots.sitemaps.push(value.to_string()),
            // Crawl-delay and the rest don't affect what may be crawled.
            _ => {}
        }
    }
    robots
}

// "search=yes, ai-train=no" -> {search: yes, ai-train: no}
fn parse_signals(value: &str) -> HashMap<String, String> {
    value.split(',')
        .filter_map(|pair| pair.split_once('='))
        .map(|(signal, setting)| (signal.trim().to_ascii_lowercase(), setting.trim().to_ascii_lowercase()))
        .filter(|(signal, _)| !signal.is_empty())
        .collect()
}

impl Robots {
    // The groups that apply to `token`: every group naming it, otherwise every `*` group (RFC 9309 2.2.1).
    fn groups_for(&self, token: &str) -> Vec<&Group> {
        let named: Vec<&Group> = self.groups.iter()
            .filter(|group| group.agents.iter().any(|agent| agent_matches(agent, token)))
            .collect();
        if !named.is_empty() {
            return named;
        }
        self.groups.iter().filter(|group| group.agents.iter().any(|agent| agent == "*")).collect()
    }

    /// Whether `token` may crawl `path` (the URL's path and query), by the rules and Content-Signal.
    pub fn check(&self, token: &str, path: &str, require_search_signal: bool) -> Verdict {
        let groups = self.groups_for(token);

        let signals = groups.iter().find_map(|group| group.signals.as_ref()).or(self.global_signals.as_ref());
        match signals.map(|signals| signals.get("search").map(String::as_str)) {
            Some(Some("yes")) => {}
            Some(Some(other)) => return Verdict::Disallowed(format!("robots.txt has Content-Signal search={other}")),
            Some(None) => return Verdict::Disallowed("robots.txt has a Content-Signal without search=yes".to_string()),
            None if require_search_signal => {
                return Verdict::Disallowed("robots.txt has no Content-Signal search=yes ([crawl] require_search_signal)".to_string())
            }
            None => {}
        }

        // robots.txt itself is always allowed (RFC 9309 2.2.2).
        if path == "/robots.txt" {
            return Verdict::Allowed;
        }
        // The longest matching pattern decides; Allow wins a tie.
        let decisive = groups.iter()
            .flat_map(|group| group.rules.iter())
            .filter(|rule| pattern_matches(&rule.pattern, path))
            .max_by_key(|rule| (rule.pattern.len(), rule.allow));
        match decisive {
            Some(rule) if !rule.allow => Verdict::Disallowed(format!("robots.txt disallows it (Disallow: {})", rule.pattern)),
            _ => Verdict::Allowed,
        }
    }
}

// A User-agent line names us if its product token (letters, digits, '-' and '_', up to anything else, so
// "LighthouseBot/1.0" counts) is ours, ignoring case.
fn agent_matches(agent: &str, token: &str) -> bool {
    let name: String = agent.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    !name.is_empty() && name.eq_ignore_ascii_case(token)
}

// RFC 9309 patterns: a prefix of the path, where `*` matches any run of characters and a trailing `$` anchors the
// end.
fn pattern_matches(pattern: &str, path: &str) -> bool {
    let (pattern, anchored) = match pattern.strip_suffix('$') {
        Some(pattern) => (pattern, true),
        None => (pattern, false),
    };
    let pattern: Vec<char> = pattern.chars().collect();
    let path: Vec<char> = path.chars().collect();
    // matched[j]: the pattern so far can end at path[..j].
    let mut matched = vec![false; path.len() + 1];
    matched[0] = true;
    for &p in &pattern {
        let mut next = vec![false; path.len() + 1];
        if p == '*' {
            let mut any = false;
            for j in 0..=path.len() {
                any |= matched[j];
                next[j] = any;
            }
        } else {
            for j in 0..path.len() {
                if matched[j] && path[j] == p {
                    next[j + 1] = true;
                }
            }
        }
        matched = next;
    }
    if anchored { matched[path.len()] } else { matched.iter().any(|&m| m) }
}

// --- fetching and caching --------------------------------------------------

pub enum Fetched {
    Rules(Robots),
    // A 4xx: no robots.txt, so no restrictions.
    Unrestricted,
    Unreachable(String),
}

// In front of OpenSearch: origin -> (when it expires, what was fetched).
static MEMORY: Lazy<Mutex<HashMap<String, (Instant, Arc<Fetched>)>>> = Lazy::new(|| Mutex::new(HashMap::new()));

/// [crawl] user_agent, for everything the server fetches from crawled sites (robots.txt and sitemaps, see
/// globals/outbound.rs) and, through the crawler agent, the crawl containers' browser. A blank one, or one with control
/// characters (which can't go in a header), means the default.
pub fn user_agent() -> String {
    CONFIG_VALUE.crawl.as_ref()
        .and_then(|crawl| crawl.user_agent.as_deref())
        .map(str::trim)
        .filter(|ua| !ua.is_empty() && !ua.chars().any(char::is_control))
        .unwrap_or(DEFAULT_USER_AGENT)
        .to_string()
}

/// The contact in `user_agent` that's still a placeholder from the docs, if there is one: an email or URL at
/// YOURDOMAIN, or at example.com/.org/.net (reserved for examples, RFC 2606). Sites like Wikimedia give crawlers they
/// can contact higher rate limits, so a placeholder means someone forgot to put theirs in.
pub fn placeholder_contact(user_agent: &str) -> Option<String> {
    user_agent
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ';' | ',' | '+' | '<' | '>'))
        .find(|contact| {
            let host = match contact.rsplit_once('@') {
                Some((_, domain)) => domain,
                None => contact.split_once("://").map(|(_, rest)| rest).unwrap_or(contact),
            };
            let host = host.split(['/', ':', '?', '#']).next().unwrap_or_default().trim_end_matches('.').to_ascii_lowercase();
            host.contains("yourdomain")
                || ["example.com", "example.org", "example.net"].iter().any(|example| host == *example || host.ends_with(&format!(".{example}")))
        })
        .map(str::to_string)
}

// The product token robots.txt groups are matched against: the user agent up to its first '/' or space.
pub fn product_token() -> String {
    let token: String = user_agent().chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if token.is_empty() { DEFAULT_PRODUCT_TOKEN.to_string() } else { token }
}

pub fn require_search_signal() -> bool {
    CONFIG_VALUE.crawl.as_ref().map(|crawl| crawl.require_search_signal).unwrap_or(false)
}

fn cache_for() -> Duration {
    let hours = CONFIG_VALUE.crawl.as_ref().and_then(|crawl| crawl.robots_cache_hours).unwrap_or(DEFAULT_CACHE_HOURS);
    Duration::from_secs(hours * 60 * 60)
}

// The robots.txt body, if there is one, as stored in OpenSearch.
async fn fetch(origin: &str) -> (Fetched, Option<String>) {
    let response = match crate::globals::outbound::get(&format!("{origin}/robots.txt")).await {
        Ok(response) => response,
        Err(e) => return (Fetched::Unreachable(e), None),
    };
    let status = response.status();
    if status.is_success() {
        let mut body = match response.bytes().await {
            Ok(body) => body.to_vec(),
            Err(e) => return (Fetched::Unreachable(format!("couldn't read {origin}/robots.txt: {e}")), None),
        };
        body.truncate(MAX_ROBOTS_BYTES);
        let text = String::from_utf8_lossy(&body).into_owned();
        (Fetched::Rules(parse(&text)), Some(text))
    } else if status.is_client_error() && status != reqwest::StatusCode::TOO_MANY_REQUESTS {
        (Fetched::Unrestricted, None)
    } else {
        (Fetched::Unreachable(format!("{origin}/robots.txt returned {status}")), None)
    }
}

/// The site's robots.txt: from memory, else from OpenSearch if it's younger than robots_cache_hours, else fetched
/// (and saved to both). `origin` is like "https://example.com".
pub async fn robots_for(origin: &str) -> Arc<Fetched> {
    if let Some((expires, fetched)) = MEMORY.lock().unwrap().get(origin) {
        if Instant::now() < *expires {
            return fetched.clone();
        }
    }
    let cache_for = cache_for();
    let remember = |fetched: Fetched, for_: Duration| {
        let fetched = Arc::new(fetched);
        MEMORY.lock().unwrap().insert(origin.to_string(), (Instant::now() + for_, fetched.clone()));
        fetched
    };

    match crate::globals::sites::get(origin).await {
        Ok(Some(site)) => {
            let age = Duration::from_millis((now_ms() - site["robots_fetched"].as_i64().unwrap_or(0)).max(0) as u64);
            if age < cache_for {
                let fetched = match (site["robots_status"].as_str(), site["robots_body"].as_str()) {
                    (Some("rules"), Some(body)) => Some(Fetched::Rules(parse(body))),
                    (Some("unrestricted"), _) => Some(Fetched::Unrestricted),
                    _ => None,
                };
                if let Some(fetched) = fetched {
                    return remember(fetched, cache_for - age);
                }
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("robots.txt cache: {e}"),
    }

    let (fetched, body) = fetch(origin).await;
    let status = match &fetched {
        Fetched::Rules(_) => Some("rules"),
        Fetched::Unrestricted => Some("unrestricted"),
        // Not saved, so it's tried again soon.
        Fetched::Unreachable(_) => None,
    };
    if let Some(status) = status {
        let fields = json!({ "robots_status": status, "robots_body": body, "robots_fetched": now_ms() });
        if let Err(e) = crate::globals::sites::update(origin, fields).await {
            log::warn!("robots.txt cache: {e}");
        }
        remember(fetched, cache_for)
    } else {
        remember(fetched, RETRY_UNREACHABLE_AFTER)
    }
}

/// Whether `url` may be crawled by its site's robots.txt.
pub async fn check(url: &str) -> Verdict {
    let Ok(parsed) = Url::parse(url) else { return Verdict::Disallowed("not a URL".to_string()) };
    let origin = parsed.origin().ascii_serialization();
    let path = match parsed.query() {
        Some(query) => format!("{}?{}", parsed.path(), query),
        None => parsed.path().to_string(),
    };
    verdict(&*robots_for(&origin).await, &path)
}

/// Whether `path` may be crawled under an already-fetched robots.txt.
pub fn verdict(fetched: &Fetched, path: &str) -> Verdict {
    match fetched {
        Fetched::Rules(robots) => robots.check(&product_token(), path, require_search_signal()),
        Fetched::Unrestricted if require_search_signal() => {
            Verdict::Disallowed("no robots.txt, so no Content-Signal search=yes ([crawl] require_search_signal)".to_string())
        }
        Fetched::Unrestricted => Verdict::Allowed,
        Fetched::Unreachable(reason) => Verdict::Unreachable(reason.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(robots: &str, path: &str) -> Verdict {
        parse(robots).check("LighthouseBot", path, false)
    }

    #[test]
    fn placeholder_contacts_are_caught() {
        let placeholder = |ua: &str| placeholder_contact(ua);
        assert_eq!(placeholder("LighthouseBot/1.0 (+YOU@YOURDOMAIN.com)").as_deref(), Some("YOU@YOURDOMAIN.com"));
        assert_eq!(placeholder("LighthouseBot/1.0 (+https://lighthouse.example.com/bot)").as_deref(), Some("https://lighthouse.example.com/bot"));
        assert_eq!(placeholder("LighthouseBot/1.0 (+https://idunno.org/bot; admin@example.com)").as_deref(), Some("admin@example.com"));
        assert_eq!(placeholder("LighthouseBot/1.0 (+lighthouse.example.org/bot)").as_deref(), Some("lighthouse.example.org/bot"));
        assert_eq!(placeholder("LighthouseBot/1.0 (+josh@idunno.org)"), None);
        assert_eq!(placeholder("LighthouseBot/1.0 (+https://github.com/lighthouse-search/lighthouse)"), None);
        assert_eq!(placeholder("LighthouseBot/1.0 (+me@myexample.com)"), None);
        assert_eq!(placeholder("LighthouseBot/1.0"), None);
    }

    fn allowed(robots: &str, path: &str) -> bool {
        check(robots, path) == Verdict::Allowed
    }

    #[test]
    fn longest_match_wins_and_allow_wins_ties() {
        let robots = "User-agent: *\nDisallow: /private\nAllow: /private/public\nDisallow: /tie\nAllow: /tie\n";
        assert!(allowed(robots, "/"));
        assert!(!allowed(robots, "/private/secret"));
        assert!(allowed(robots, "/private/public/page"));
        assert!(allowed(robots, "/tie"));
    }

    #[test]
    fn wildcards_and_anchors() {
        let robots = "User-agent: *\nDisallow: /*.pdf$\nDisallow: /search*q=\n";
        assert!(!allowed(robots, "/files/report.pdf"));
        assert!(allowed(robots, "/files/report.pdf?download=1"));
        assert!(!allowed(robots, "/search?lang=en&q=x"));
        assert!(allowed(robots, "/searching"));
    }

    #[test]
    fn our_group_replaces_the_star_group() {
        let robots = "User-agent: *\nDisallow: /\n\nUser-agent: lighthousebot/2.0\nUser-agent: other\nDisallow: /nope\n";
        assert!(allowed(robots, "/page"));
        assert!(!allowed(robots, "/nope"));
        // Someone else's group doesn't apply to us.
        assert!(!allowed("User-agent: OtherBot\nAllow: /\n\nUser-agent: *\nDisallow: /\n", "/page"));
    }

    #[test]
    fn empty_disallow_and_no_rules_allow_everything() {
        assert!(allowed("User-agent: *\nDisallow:\n", "/anything"));
        assert!(allowed("", "/anything"));
        assert!(allowed("User-agent: *\nDisallow: /\n", "/robots.txt"));
    }

    #[test]
    fn content_signal_must_allow_search() {
        let yes = "User-Agent: *\nContent-Signal: search=yes, ai-train=no\nAllow: /\n";
        assert!(allowed(yes, "/page"));
        let no = "User-Agent: *\nContent-Signal: search=no, ai-train=no\nAllow: /\n";
        assert!(!allowed(no, "/page"));
        let without_search = "User-Agent: *\nContent-Signal: ai-train=no\nAllow: /\n";
        assert!(!allowed(without_search, "/page"));
        // Before any group, it applies to everyone.
        assert!(!allowed("Content-Signal: SEARCH=No\nUser-agent: *\nAllow: /\n", "/page"));
        // Even when it allows search, the rules still apply.
        assert!(!allowed("User-Agent: *\nContent-Signal: search=yes\nDisallow: /private\n", "/private/x"));
    }

    #[test]
    fn no_content_signal_means_no_preference_unless_required() {
        let robots = "User-agent: *\nAllow: /\n";
        assert!(allowed(robots, "/page"));
        assert!(parse(robots).check("LighthouseBot", "/page", true) != Verdict::Allowed);
        assert_eq!(parse("User-agent: *\nContent-Signal: search=yes\n").check("LighthouseBot", "/page", true), Verdict::Allowed);
    }

    #[test]
    fn ignores_comments_and_other_records() {
        let robots = "# hi\nUser-agent: * # everyone\nCrawl-delay: 5\nSitemap: https://x/sitemap.xml\nDisallow: /a # not /b\n";
        assert!(!allowed(robots, "/a"));
        assert!(allowed(robots, "/b"));
        // Sitemap lines don't end the group, and are collected.
        assert_eq!(parse(robots).sitemaps, vec!["https://x/sitemap.xml".to_string()]);
    }
}
