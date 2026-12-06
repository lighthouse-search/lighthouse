// Lighthouse's own authentication (it used to be Guard + hades-auth).
//
// Accounts sign in with an email and password. Signing in enrols a device: the client generates an ed25519 keypair,
// sends the public key with the email and password, and gets back a device id. From then on it signs every request
// with an RFC 9421 HTTP Message Signature (keyid = device id), which `verify_request` checks. The private key never
// leaves the client, and the server only holds public keys, so a leaked database can't be used to sign in.
// Signing out deletes the device.

use std::error::Error;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use rand::rngs::SysRng;
use rand::TryRng;

use axum::http::request::Parts;

use base64::prelude::*;
use sha2::{Digest, Sha256};

use diesel::prelude::*;
use diesel::MysqlConnection;

use crate::global::{generate_random_id, now_ms};
use crate::globals::http_signature::{self, RequestContext};
use crate::structs::*;
use crate::tables::*;

pub const PASSWORD_RESET_LIFETIME_MS: i64 = 60 * 60 * 1000;
// How old a request signature can be. There's no nonce, so a captured request can be replayed within this window.
const SIGNATURE_MAX_AGE_SECS: i64 = 300;
// Every signed request has to cover these, so a signature can't be lifted onto a different method, host, path or query.
const REQUIRED_COMPONENTS: [&str; 4] = ["@method", "@authority", "@path", "@query"];

pub const PASSWORD_MIN_LENGTH: usize = 8;
// Argon2 cost doesn't grow with input length much, but there's no reason to accept megabytes.
pub const PASSWORD_MAX_LENGTH: usize = 256;

// Argon2id with the crate's defaults (19 MiB, 2 iterations, 1 lane: OWASP's recommended minimum) and a fresh random
// salt from the OS, which the crate generates. The result is a PHC string ("$argon2id$v=19$m=...,t=...,p=...$<salt>$<hash>"), so the salt and parameters
// travel with the hash and can be raised later without breaking existing passwords.
// Hashing is deliberately slow, so it runs off the async workers.
pub async fn hash_password(password: String) -> Result<String, Box<dyn Error + Send + Sync>> {
    tokio::task::spawn_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
            .map_err(|e| format!("Failed to hash password: {}", e).into())
    }).await?
}

pub async fn verify_password(password: String, password_hash: String) -> bool {
    tokio::task::spawn_blocking(move || {
        match PasswordHash::new(&password_hash) {
            Ok(parsed) => Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok(),
            Err(e) => {
                eprintln!("Stored password hash is invalid: {}", e);
                false
            }
        }
    }).await.unwrap_or(false)
}

// A hash of a throwaway password, verified against when the email doesn't exist, so a sign-in for an unknown
// email takes as long as one with a wrong password (otherwise the timing tells you which emails have accounts).
static DUMMY_HASH: once_cell::sync::Lazy<String> = once_cell::sync::Lazy::new(|| {
    Argon2::default().hash_password(b"dummy password").expect("Failed to hash dummy password").to_string()
});

pub async fn verify_dummy_password(password: String) {
    let hash = tokio::task::spawn_blocking(|| DUMMY_HASH.clone()).await.unwrap_or_default();
    verify_password(password, hash).await;
}

// 256 random bits, URL-safe. Only the SHA-256 of a token is stored, so a leaked database can't be used to reset a password.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    SysRng.try_fill_bytes(&mut bytes).expect("The OS random source failed");
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

pub fn token_hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|byte| format!("{:02x}", byte)).collect()
}

pub fn normalise_email(email: &str) -> String {
    email.trim().to_lowercase()
}

// Deliberately loose: one "@" with something either side and no whitespace. Whether it's real is up to the inbox.
pub fn email_validation(email: &str) -> bool {
    let parts: Vec<&str> = email.split('@').collect();
    email.len() <= 254 && parts.len() == 2 && !parts[0].is_empty() && parts[1].contains('.') && !email.chars().any(|c| c.is_whitespace())
}

pub fn password_validation(password: &str) -> Result<(), String> {
    let length = password.chars().count();
    if length < PASSWORD_MIN_LENGTH {
        return Err(format!("Passwords must be at least {} characters.", PASSWORD_MIN_LENGTH));
    }
    if length > PASSWORD_MAX_LENGTH {
        return Err(format!("Passwords can't be longer than {} characters.", PASSWORD_MAX_LENGTH));
    }
    Ok(())
}

// A device's public key: a raw 32-byte ed25519 key, base64 (what WebCrypto's exportKey("raw", ...) gives, encoded).
pub fn public_key_validation(public_key: &str) -> Result<(), String> {
    let bytes = BASE64_STANDARD.decode(public_key.trim()).map_err(|_| "body.public_key isn't valid base64.".to_string())?;
    if bytes.len() != 32 {
        return Err("body.public_key must be a raw 32-byte ed25519 public key.".to_string());
    }
    let key: [u8; 32] = bytes.try_into().unwrap();
    ed25519_dalek::VerifyingKey::from_bytes(&key).map_err(|_| "body.public_key isn't a valid ed25519 public key.".to_string())?;
    Ok(())
}

pub enum NewAccountError {
    // Bad input; the message says what to fix.
    Invalid(String),
    // The email already belongs to someone.
    Taken(String),
    Failed(String),
}

/// Creates an account with a password after the same checks signup makes. Used by signup and the CLI.
pub async fn create_account(db: &mut MysqlConnection, email: &str, name: Option<String>, password: String) -> Result<Accounts, NewAccountError> {
    let email = normalise_email(email);
    let name = name.map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
    if !email_validation(&email) {
        return Err(NewAccountError::Invalid("That doesn't look like an email address.".to_string()));
    }
    password_validation(&password).map_err(NewAccountError::Invalid)?;
    if name.as_ref().map(|name| name.chars().count() > 100).unwrap_or(false) {
        return Err(NewAccountError::Invalid("Names can't be longer than 100 characters.".to_string()));
    }

    let failed = |e: diesel::result::Error| NewAccountError::Failed(e.to_string());
    // The column's collation is case-insensitive, so this also catches the same email in different case.
    let email_in_use = accounts::table.filter(accounts::email.eq(&email)).select(accounts::id).first::<String>(db).optional().map_err(failed)?;
    if email_in_use.is_some() {
        return Err(NewAccountError::Taken("An account with that email already exists. Try signing in, or reset your password.".to_string()));
    }

    let password_hash = hash_password(password).await.map_err(|e| NewAccountError::Failed(e.to_string()))?;
    let account = Accounts {
        id: generate_random_id(),
        name,
        username: None,
        email: Some(email),
        profile_pic: None,
        pronouns: None,
        created: Some(now_ms()),
        locked: Some(false),
        suspended: Some(false),
        admin: false,
    };
    db.transaction::<_, diesel::result::Error, _>(|db| {
        diesel::insert_into(accounts::table).values(&account).execute(db)?;
        password_set(db, &account.id, &password_hash)?;
        Ok(())
    }).map_err(failed)?;
    Ok(account)
}

pub fn password_set(db: &mut MysqlConnection, account_id: &str, password_hash: &str) -> QueryResult<usize> {
    diesel::replace_into(passwords::table)
    .values((
        passwords::account_id.eq(account_id),
        passwords::password_hash.eq(password_hash),
        passwords::updated.eq(Some(now_ms()))
    ))
    .execute(db)
}

// Enrols a device for an account and returns its id (the keyid it signs with).
pub fn device_create(db: &mut MysqlConnection, account_id: &str, public_key: &str, name: Option<String>) -> QueryResult<String> {
    let device = Device {
        id: generate_random_id(),
        account_id: account_id.to_string(),
        name: name.map(|name| name.chars().take(100).collect()),
        public_key: public_key.trim().to_string(),
        created: now_ms()
    };
    diesel::insert_into(device::table).values(&device).execute(db)?;
    Ok(device.id)
}

pub fn device_delete(db: &mut MysqlConnection, device_id: &str) -> QueryResult<usize> {
    diesel::delete(device::table.filter(device::id.eq(device_id))).execute(db)
}

// Signs someone out everywhere (e.g. after a password reset), or everywhere but `keep` (after a password change).
pub fn devices_delete_all(db: &mut MysqlConnection, account_id: &str, keep: Option<&str>) -> QueryResult<usize> {
    let query = device::table.filter(device::account_id.eq(account_id)).into_boxed();
    let query = match keep {
        Some(keep) => query.filter(device::id.ne(keep.to_string())),
        None => query
    };
    // Boxed queries can't be deleted directly, so delete by the ids they select.
    let ids: Vec<String> = query.select(device::id).load(db)?;
    diesel::delete(device::table.filter(device::id.eq_any(ids))).execute(db)
}

// Crawler VPSs sign their requests with keyid "crawler:<id>" and the key of that [[crawler]] in the config, rather
// than as a device (see globals/crawl_token.rs).
pub const CRAWLER_KEYID_PREFIX: &str = "crawler:";

// Who signed a request.
pub enum RequestSigner {
    Device(RequestAuthenticationOutput),
    Crawler(CrawlerAuthenticationOutput),
}

/// Checks a request's RFC 9421 signature against the device (or crawler) it names, and returns who sent it.
/// `body` is the whole request body: when there is one, the signature has to cover its Content-Digest.
pub fn verify_request(db: &mut MysqlConnection, parts: &Parts, body: &[u8]) -> Result<RequestSigner, String> {
    let header = |name: &str| parts.headers.get(name).and_then(|value| value.to_str().ok());

    let signature_input = header("signature-input").ok_or("Missing Signature-Input header.")?;
    let signature = header("signature").ok_or("Missing Signature header.")?;
    let parsed = http_signature::parse(signature_input, signature)?;

    for component in REQUIRED_COMPONENTS {
        if !parsed.components.iter().any(|covered| covered == component) {
            return Err(format!("The signature must cover \"{}\".", component));
        }
    }
    if !body.is_empty() && !parsed.components.iter().any(|covered| covered == "content-digest") {
        return Err("The signature must cover \"content-digest\" when the request has a body.".to_string());
    }

    let (public_key, signer) = if let Some(crawler_id) = parsed.keyid.strip_prefix(CRAWLER_KEYID_PREFIX) {
        let crawler = crate::CONFIG_VALUE.crawler.iter().find(|crawler| crawler.id == crawler_id)
            .ok_or("Unknown crawler (it isn't a [[crawler]] in the server's config).")?;
        (crawler.public_key.clone(), RequestSigner::Crawler(CrawlerAuthenticationOutput { crawler_id: crawler.id.clone() }))
    } else {
        let row: Option<(Device, Accounts)> = device::table
        .inner_join(accounts::table.on(accounts::id.eq(device::account_id)))
        .filter(device::id.eq(&parsed.keyid))
        .select((device::all_columns, accounts::all_columns))
        .first(db)
        .optional()
        .map_err(|e| format!("Database error: {}", e))?;
        let (device, account) = row.ok_or("Unknown device (it may have been signed out).")?;
        if account.is_suspended() {
            return Err("This account is suspended.".to_string());
        }
        (device.public_key, RequestSigner::Device(RequestAuthenticationOutput {
            account_id: device.account_id,
            device_id: device.id
        }))
    };

    // HTTP/2 carries the authority in the URI, HTTP/1.1 in the Host header.
    let authority = parts.uri.authority().map(|authority| authority.as_str()).or(header("host")).ok_or("Missing Host header.")?;
    let ctx = RequestContext {
        method: parts.method.as_str(),
        authority,
        path: parts.uri.path(),
        query: parts.uri.query(),
        content_digest: header("content-digest"),
        body: Some(body),
    };
    http_signature::verify_parsed(&parsed, &public_key, Some(&ctx), Some(SIGNATURE_MAX_AGE_SECS))?;

    Ok(signer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn new_hashes_round_trip() {
        let hash = hash_password("correct horse battery".to_string()).await.unwrap();
        assert!(hash.starts_with("$argon2id$"), "{hash}");
        assert!(verify_password("correct horse battery".to_string(), hash.clone()).await);
        assert!(!verify_password("wrong horse battery".to_string(), hash).await);
    }

    // Made by argon2 0.5 (Lighthouse's first own-auth release); stored passwords must keep working across upgrades.
    #[tokio::test]
    async fn verifies_hashes_from_argon2_0_5() {
        let hash = "$argon2id$v=19$m=19456,t=2,p=1$lsDGwLHgPcuGOuquo3EMtg$Jr4o067yCnJZTere/R/lp1d1atu5eWgFjb4digbIrp0".to_string();
        assert!(verify_password("reset password value".to_string(), hash.clone()).await);
        assert!(!verify_password("reset password valuE".to_string(), hash).await);
    }
}
