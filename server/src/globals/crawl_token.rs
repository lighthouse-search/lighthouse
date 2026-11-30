// Crawler keys and crawl tokens.
//
// Each crawler VPS has an ed25519 keypair (`lighthouse crawler keygen`). The public key goes in the server config as a
// [[crawler]] entry; the private key stays on the VPS. The VPS's agent signs its own requests (claiming jobs from
// the queue) with it, and mints a crawl token for every container it starts.
//
// A crawl container renders pages from the open web, so it has to be assumed compromised by whatever it loads. Its
// token is therefore locked to one site (the host of the URL it was given) and one job, and expires soon after: the
// server only accepts pages from that site with it. Every job gets a fresh container, so a hostile page can't
// reach the next site's crawl either. The worst a compromised container can do is change what's indexed for its
// own site, which the site's owner could do anyway by changing the site.
//
// A token is `<payload>.<signature>`, both base64url without padding: the payload is the JSON claims, and the
// signature is ed25519 over TOKEN_DOMAIN followed by the encoded payload.

use base64::prelude::*;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::rngs::SysRng;
use rand::TryRng;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::structs::ConfigCrawler;

// Separates crawl token signatures from anything else the key signs (RFC 9421 request signatures).
const TOKEN_DOMAIN: &[u8] = b"lighthouse-crawl-token-v1.";
// Allowed clock skew between the crawler VPS and the server.
const CLOCK_SKEW_SECS: i64 = 30;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CrawlClaims {
    // The [[crawler]] id that signed the token.
    pub crawler: String,
    // The only site the token can index pages for, from `site_of`.
    pub site: String,
    // The crawler_queue id this token was minted for.
    pub job: i64,
    // Issued at and expires at, in seconds since the epoch.
    pub iat: i64,
    pub exp: i64,
}

pub fn generate_signing_key() -> SigningKey {
    let mut seed = [0u8; 32];
    SysRng.try_fill_bytes(&mut seed).expect("The OS random source failed");
    SigningKey::from_bytes(&seed)
}

// Private keys are stored and passed around as the base64 32-byte seed.
pub fn signing_key_to_base64(key: &SigningKey) -> String {
    BASE64_STANDARD.encode(key.to_bytes())
}

pub fn signing_key_from_base64(value: &str) -> Result<SigningKey, String> {
    let bytes = BASE64_STANDARD.decode(value.trim()).map_err(|_| "The crawler private key isn't valid base64.".to_string())?;
    let seed: [u8; 32] = bytes.try_into().map_err(|_| "The crawler private key must be a 32-byte ed25519 seed.".to_string())?;
    Ok(SigningKey::from_bytes(&seed))
}

// The format device and [[crawler]] public keys are stored in: the raw 32-byte key, base64.
pub fn public_key_base64(key: &SigningKey) -> String {
    BASE64_STANDARD.encode(key.verifying_key().to_bytes())
}

// Crawler ids end up in config files, keyids and container names, so they're kept plain.
pub fn crawler_id_validation(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') {
        return Err("Crawler ids must be 1-64 characters of A-Z, a-z, 0-9, '-', '_' and '.'.".to_string());
    }
    Ok(())
}

// What a token is locked to: the URL's host, lowercase, plus the port when it isn't the scheme's default. Only
// http(s) URLs have one.
pub fn site_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    Some(match url.port() {
        Some(port) => format!("{}:{}", host, port),
        None => host,
    })
}

pub fn mint(key: &SigningKey, claims: &CrawlClaims) -> String {
    let payload = BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("Failed to serialise crawl claims"));
    let signature = key.sign(&[TOKEN_DOMAIN, payload.as_bytes()].concat());
    format!("{}.{}", payload, BASE64_URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}

// Checks a token was signed by the [[crawler]] it names and hasn't expired, and returns its claims. The caller
// still has to check that what's being indexed belongs to claims.site.
pub fn verify(token: &str, crawlers: &[ConfigCrawler], now_secs: i64) -> Result<CrawlClaims, String> {
    let (payload, signature) = token.trim().split_once('.').ok_or("Malformed crawl token.")?;
    let claims: CrawlClaims = BASE64_URL_SAFE_NO_PAD.decode(payload).ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .ok_or("Malformed crawl token.")?;

    let crawler = crawlers.iter().find(|crawler| crawler.id == claims.crawler).ok_or("The crawl token is from an unknown crawler.")?;
    let key_bytes: [u8; 32] = BASE64_STANDARD.decode(crawler.public_key.trim()).ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| format!("[[crawler]] \"{}\" has an invalid public_key.", crawler.id))?;
    let key = VerifyingKey::from_bytes(&key_bytes).map_err(|_| format!("[[crawler]] \"{}\" has an invalid public_key.", crawler.id))?;
    let signature: [u8; 64] = BASE64_URL_SAFE_NO_PAD.decode(signature).ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or("Malformed crawl token.")?;
    key.verify_strict(&[TOKEN_DOMAIN, payload.as_bytes()].concat(), &Signature::from_bytes(&signature))
        .map_err(|_| "The crawl token's signature doesn't verify.")?;

    if claims.iat > now_secs + CLOCK_SKEW_SECS {
        return Err("The crawl token was issued in the future.".to_string());
    }
    if claims.exp + CLOCK_SKEW_SECS < now_secs {
        return Err("The crawl token has expired.".to_string());
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crawler(id: &str, key: &SigningKey) -> ConfigCrawler {
        ConfigCrawler { id: id.to_string(), public_key: public_key_base64(key) }
    }

    fn claims(now: i64) -> CrawlClaims {
        CrawlClaims { crawler: "vps-1".to_string(), site: "example.com".to_string(), job: 42, iat: now, exp: now + 600 }
    }

    #[test]
    fn round_trips() {
        let key = generate_signing_key();
        let token = mint(&key, &claims(1000));
        assert_eq!(verify(&token, &[crawler("vps-1", &key)], 1000).unwrap(), claims(1000));
    }

    #[test]
    fn private_key_round_trips() {
        let key = generate_signing_key();
        assert_eq!(signing_key_from_base64(&signing_key_to_base64(&key)).unwrap().to_bytes(), key.to_bytes());
    }

    #[test]
    fn rejects_other_crawlers_key() {
        let key = generate_signing_key();
        let token = mint(&key, &claims(1000));
        assert!(verify(&token, &[crawler("vps-1", &generate_signing_key())], 1000).is_err());
        assert!(verify(&token, &[crawler("vps-2", &key)], 1000).is_err());
    }

    #[test]
    fn rejects_changed_site() {
        let key = generate_signing_key();
        let token = mint(&key, &claims(1000));
        let (_, signature) = token.split_once('.').unwrap();
        let mut forged = claims(1000);
        forged.site = "victim.example".to_string();
        let payload = BASE64_URL_SAFE_NO_PAD.encode(serde_json::to_vec(&forged).unwrap());
        assert!(verify(&format!("{}.{}", payload, signature), &[crawler("vps-1", &key)], 1000).is_err());
    }

    #[test]
    fn rejects_expired() {
        let key = generate_signing_key();
        let token = mint(&key, &claims(1000));
        assert!(verify(&token, &[crawler("vps-1", &key)], 1000 + 600 + CLOCK_SKEW_SECS + 1).is_err());
    }

    #[test]
    fn sites() {
        assert_eq!(site_of("https://En.Wikipedia.org/wiki/X").as_deref(), Some("en.wikipedia.org"));
        assert_eq!(site_of("http://example.com:8080/").as_deref(), Some("example.com:8080"));
        assert_eq!(site_of("https://example.com:443/").as_deref(), Some("example.com"));
        assert_eq!(site_of("file:///etc/passwd"), None);
        assert_eq!(site_of("not a url"), None);
    }
}
