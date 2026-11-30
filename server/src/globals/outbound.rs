// The HTTP client the Lighthouse server uses to fetch from the sites being crawled (robots.txt and sitemaps).
//
// Those URLs come from the open web (links on crawled pages, robots.txt Sitemap lines), so the client only connects
// to the public internet. Loopback, private, link-local (including cloud metadata, 169.254.169.254), CGNAT and other
// special-purpose addresses are refused, whether a URL names them directly, a hostname resolves to them, or a
// redirect leads there. Otherwise a page could point the server at its own internal services. (The crawl containers
// are kept off private networks by the crawler VPS's firewall instead, see cli/crawler_network.rs.)

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use once_cell::sync::Lazy;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

pub static CLIENT: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(crate::globals::robots::user_agent())
        .dns_resolver(Arc::new(PublicResolver))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if !url_allowed(attempt.url()) {
                attempt.error("redirected to an address that isn't on the public internet")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .expect("Failed to build the outbound HTTP client")
});

/// GETs `url` if it's an http(s) URL that doesn't name a non-public address (hostnames are checked as they resolve).
pub async fn get(url: &str) -> Result<reqwest::Response, String> {
    let parsed = Url::parse(url).map_err(|e| format!("{url} isn't a URL: {e}"))?;
    if !url_allowed(&parsed) {
        return Err(format!("{url} isn't on the public internet"));
    }
    CLIENT.get(parsed).send().await.map_err(|e| format!("couldn't fetch {url}: {e:#}"))
}

// http(s), and not an IP address that isn't public. Hostnames are left to PublicResolver.
fn url_allowed(url: &Url) -> bool {
    if url.scheme() != "http" && url.scheme() != "https" {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(ip)) => is_public(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_public(IpAddr::V6(ip)),
        Some(Host::Domain(_)) => true,
        None => false,
    }
}

// Resolves hostnames, dropping addresses that aren't public; a name with only those fails to resolve.
struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?
                .filter(|addr| is_public(addr.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(format!("{host} doesn't resolve to a public address").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Whether `ip` is on the public internet (not loopback, private, link-local, CGNAT, multicast, documentation,
/// benchmarking, reserved or unspecified).
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified() || ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_broadcast()
        || ip.is_documentation() || ip.is_multicast()
        || a == 0                                   // 0.0.0.0/8
        || (a == 100 && (64..128).contains(&b))     // 100.64.0.0/10 CGNAT
        || (a == 192 && b == 0 && c == 0)           // 192.0.0.0/24 protocol assignments
        || (a == 198 && (b == 18 || b == 19))       // 198.18.0.0/15 benchmarking
        || a >= 240)                                // 240.0.0.0/4 reserved
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    // IPv4-mapped (::ffff:a.b.c.d) and -compatible (::a.b.c.d) addresses are the IPv4 address.
    if let Some(v4) = ip.to_ipv4() {
        return !ip.is_loopback() && is_public_v4(v4);
    }
    let s = ip.segments();
    !(ip.is_unspecified() || ip.is_loopback() || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00                // fc00::/7 unique local
        || (s[0] & 0xffc0) == 0xfe80                // fe80::/10 link-local
        || (s[0] == 0x2001 && s[1] == 0x0db8)       // 2001:db8::/32 documentation
        || (s[0] == 0x0064 && s[1] == 0xff9b))      // 64:ff9b::/96 NAT64, which reaches IPv4 (maybe private)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public(ip: &str) -> bool {
        is_public(ip.parse().unwrap())
    }

    #[test]
    fn only_public_addresses() {
        for ip in ["8.8.8.8", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(public(ip), "{ip}");
        }
        for ip in [
            "127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0",
            "198.18.0.1", "240.0.0.1", "255.255.255.255", "::1", "::", "fd00::1", "fe80::1", "::ffff:127.0.0.1",
            "::ffff:10.0.0.1", "64:ff9b::a00:1", "2001:db8::1",
        ] {
            assert!(!public(ip), "{ip}");
        }
    }

    #[test]
    fn urls_naming_private_addresses_are_refused() {
        let allowed = |url: &str| url_allowed(&Url::parse(url).unwrap());
        assert!(allowed("https://example.com/robots.txt"));
        assert!(!allowed("http://169.254.169.254/latest/meta-data/"));
        assert!(!allowed("http://[::1]:8080/"));
        assert!(!allowed("file:///etc/passwd"));
    }
}
