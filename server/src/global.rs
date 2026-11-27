use std::error::Error;
use std::time::{SystemTime, UNIX_EPOCH};
use std::env;

use rand::rngs::SysRng;
use rand::TryRng;

use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};

use crate::CONFIG_VALUE;

pub async fn send_email(email: String, subject: String, message: String) -> Result<bool, Box<dyn Error>> {
    // Set limit on email characters, in-case someone wants to have a laugh. 500 is very generous.
    if (email.len() > 500) {
        return Err("The email provided is over 500 characters.".into());
    }

    let smtp = CONFIG_VALUE.smtp.clone().ok_or("Missing config.smtp")?;

    // NOTE: We're not stupid, Lettre validates the input here via .parse. It's absolutely vital .parse is here for safety.

    let from = format!("{} <{}>", smtp.from_alias.expect("Missing from_alias"), smtp.from_header.clone().expect("Missing from_header"));
    let mut reply_to = format!("<{}>", smtp.from_header.expect("Missing from_header"));
    let to = format!("<{}>", email);

    if (smtp.reply_to_address.is_none() == false) {
        reply_to = format!("<{}>", smtp.reply_to_address.expect("Missing reply_to_address"));
    }

    // NOTE: IT IS ABSOLUTELY VITAL .PARSE IS HERE, ON ALL INPUTS, FOR SAFETY. Lettre validates the input here via .parse, injection is possible without .parse.
    let email_packet = Message::builder()
    .from(from.parse()?)
    .reply_to(reply_to.parse()?)
    .to(to.parse()?)
    .subject(subject)
    .header(ContentType::TEXT_PLAIN)
    .body(String::from(message))?;

    // Check for password and get it.
    let password = env::var(smtp.password_env.expect("Missing password_env"))
        .map_err(|_| "The environment variable specified in config.smtp.password_env is missing.")?;

    let creds = Credentials::new(smtp.username.expect("Missing username"), password);

    // Open a remote connection to SMTP server
    let mailer = SmtpTransport::relay(&smtp.host.expect("Missing host"))?
        .credentials(creds)
        .build();

    // Send the email
    match mailer.send(&email_packet) {
        Ok(_) => Ok(true),
        Err(e) => Err(format!("Could not send email: {:?}", e).into()),
    }
}

// Ids for accounts and devices: 11 characters from the URL-safe alphabet (A-Z a-z 0-9 - _), from the OS's secure
// random source. 64^11 (about 7e19) possibilities, so collisions aren't a practical concern. Older ids (20 capital
// letters and a timestamp) stay as they are; both kinds are valid everywhere.
pub fn generate_random_id() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 11];
    SysRng.try_fill_bytes(&mut bytes).expect("The OS random source failed");
    // 64 divides 256 evenly, so taking each byte mod 64 keeps every character equally likely.
    bytes.iter().map(|byte| ALPHABET[(*byte % 64) as usize] as char).collect()
}

// The frontend, for links in emails, e.g. password resets.
pub fn frontend_url() -> String {
    env::var("LIGHTHOUSE_FRONTEND_URL").unwrap_or("https://localhost:5454".to_string()).trim_end_matches('/').to_string()
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Failed to get duration since unix epoch")
        .as_millis() as i64
}

pub fn get_timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

pub fn is_null_or_whitespace(data: Option<String>) -> bool {
    if data.is_none()  {
        return true;
    }
    let s = data.unwrap();
    match s {
        string if string == "null" || string == "undefined" => true,
        string => string.trim().is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_eleven_url_safe_characters_and_distinct() {
        let ids: std::collections::HashSet<String> = (0..10_000).map(|_| generate_random_id()).collect();
        assert_eq!(ids.len(), 10_000);
        for id in &ids {
            assert_eq!(id.len(), 11);
            assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{id}");
        }
    }
}
