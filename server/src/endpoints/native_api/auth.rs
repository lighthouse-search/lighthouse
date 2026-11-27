use axum::Json;
use axum::http::StatusCode;

use diesel::prelude::*;

use serde::Deserialize;
use serde_json::json;

use crate::global::{frontend_url, now_ms, send_email};
use crate::globals::auth::*;
use crate::structs::*;
use crate::responses::*;
use crate::tables::*;
use crate::CONFIG_VALUE;

fn required(value: Option<String>, name: &str) -> Result<String, Api_error> {
    value.filter(|value| !value.is_empty()).ok_or(Api_error::bad_request(&format!("body.{} is required.", name)))
}

// Enrols the client's key as a new device for the account. The client signs everything after this with that key.
fn signed_in_response(db: &mut diesel::MysqlConnection, account: &Accounts, public_key: &str, device_name: Option<String>) -> Api_result {
    let device_id = device_create(db, &account.id, public_key, device_name)?;
    ok(json!({ "ok": true, "account_id": account.id, "device_id": device_id }))
}

#[derive(Deserialize)]
pub struct Auth_signup_body {
    pub email: Option<String>,
    pub password: Option<String>,
    pub name: Option<String>,
    // The new device's ed25519 public key: raw 32 bytes, base64.
    pub public_key: Option<String>,
    pub device_name: Option<String>,
}

pub async fn auth_signup(Json(body): Json<Auth_signup_body>) -> Api_result {
    if (!crate::globals::access::allow_signup()) {
        return Err(Api_error::forbidden("Signups are closed."));
    }
    let email = required(body.email, "email")?;
    let password = required(body.password, "password")?;
    let public_key = required(body.public_key, "public_key")?;
    public_key_validation(&public_key).map_err(|message| Api_error::bad_request(&message))?;

    let mut db = crate::DB_POOL.get()?;
    let account = create_account(&mut db, &email, body.name, password).await.map_err(|e| match e {
        New_account_error::Invalid(message) => Api_error::bad_request(&message),
        New_account_error::Taken(message) => Api_error(StatusCode::CONFLICT, error_message(&message)),
        New_account_error::Failed(message) => {
            eprintln!("Signup failed: {}", message);
            Api_error::internal("Something went wrong creating your account.")
        }
    })?;

    signed_in_response(&mut db, &account, &public_key, body.device_name)
}

#[derive(Deserialize)]
pub struct Auth_signin_body {
    pub email: Option<String>,
    pub password: Option<String>,
    // The new device's ed25519 public key: raw 32 bytes, base64.
    pub public_key: Option<String>,
    pub device_name: Option<String>,
}

pub async fn auth_signin(Json(body): Json<Auth_signin_body>) -> Api_result {
    let email = normalise_email(&required(body.email, "email")?);
    let password = required(body.password, "password")?;
    let public_key = required(body.public_key, "public_key")?;
    public_key_validation(&public_key).map_err(|message| Api_error::bad_request(&message))?;

    let mut db = crate::DB_POOL.get()?;

    let row: Option<(Accounts, Option<String>)> = accounts::table
    .left_join(passwords::table.on(passwords::account_id.eq(accounts::id)))
    .filter(accounts::email.eq(&email))
    .select((accounts::all_columns, passwords::password_hash.nullable()))
    .first(&mut db)
    .optional()?;

    // Same message (and, via the dummy hash, same timing) whether the email is unknown, has no password yet, or the
    // password is wrong, so this can't be used to find out who has an account.
    let incorrect = Api_error(StatusCode::UNAUTHORIZED, json!({
        "error": true,
        "unauthorized": true,
        "message": "Incorrect email or password. If you haven't set a password yet, use \"Forgot password?\" to set one."
    }));

    let account = match row {
        Some((account, Some(password_hash))) => {
            if (verify_password(password, password_hash).await == false) {
                return Err(incorrect);
            }
            account
        },
        _ => {
            verify_dummy_password(password).await;
            return Err(incorrect);
        }
    };

    if (account.is_suspended()) {
        return Err(Api_error::forbidden("This account is suspended."));
    }

    signed_in_response(&mut db, &account, &public_key, body.device_name)
}

// Signs out the device that signed this request.
pub async fn auth_signout(auth: Request_authentication_output) -> Api_result {
    let mut db = crate::DB_POOL.get()?;
    device_delete(&mut db, &auth.device_id)?;
    ok(json!({ "ok": true }))
}

#[derive(Deserialize)]
pub struct Auth_password_update_body {
    pub current_password: Option<String>,
    pub new_password: Option<String>,
}

// Changes the signed-in person's password and signs out their other devices.
pub async fn auth_password_update(auth: Request_authentication_output, Json(body): Json<Auth_password_update_body>) -> Api_result {
    let current_password = required(body.current_password, "current_password")?;
    let new_password = required(body.new_password, "new_password")?;
    password_validation(&new_password).map_err(|message| Api_error::bad_request(&message))?;

    let mut db = crate::DB_POOL.get()?;

    let current_hash: Option<String> = passwords::table
    .filter(passwords::account_id.eq(&auth.account_id))
    .select(passwords::password_hash)
    .first(&mut db)
    .optional()?;
    let current_ok = match current_hash {
        Some(hash) => verify_password(current_password, hash).await,
        None => false
    };
    if (current_ok == false) {
        return Err(Api_error::forbidden("Your current password is incorrect."));
    }

    let password_hash = hash_password(new_password).await.map_err(|e| {
        eprintln!("{}", e);
        Api_error::internal("Something went wrong changing your password.")
    })?;

    db.transaction::<_, diesel::result::Error, _>(|db| {
        password_set(db, &auth.account_id, &password_hash)?;
        devices_delete_all(db, &auth.account_id, Some(&auth.device_id))?;
        Ok(())
    })?;

    ok(json!({ "ok": true }))
}

#[derive(Deserialize)]
pub struct Auth_password_reset_request_body {
    pub email: Option<String>,
}

// Emails a link to set a new password. Also how accounts from the Guard era set their first one.
// Always answers ok, so it can't be used to find out who has an account.
pub async fn auth_password_reset_request(Json(body): Json<Auth_password_reset_request_body>) -> Api_result {
    let email = normalise_email(&required(body.email, "email")?);
    let mut db = crate::DB_POOL.get()?;

    let account: Option<Accounts> = accounts::table
    .filter(accounts::email.eq(&email))
    .select(accounts::all_columns)
    .first(&mut db)
    .optional()?;

    if let Some(account) = account.filter(|account| !account.is_suspended()) {
        let token = generate_token();
        let now = now_ms();
        diesel::delete(password_resets::table.filter(password_resets::account_id.eq(&account.id))).execute(&mut db)?;
        diesel::insert_into(password_resets::table)
        .values((
            password_resets::id.eq(token_hash(&token)),
            password_resets::account_id.eq(&account.id),
            password_resets::created.eq(Some(now)),
            password_resets::expires.eq(now + PASSWORD_RESET_LIFETIME_MS)
        ))
        .execute(&mut db)?;

        let link = format!("{}/reset-password?token={}", frontend_url(), token);
        let recipient = account.email.unwrap_or(email);
        if (CONFIG_VALUE.smtp.is_none()) {
            eprintln!("Can't send a password reset email: config.smtp is missing. Reset link for {}: {}", account.id, link);
        } else {
            // In the background, so the response time doesn't reveal whether an email was sent.
            tokio::spawn(async move {
                let message = format!(
                    "Hi,\n\nUse this link to set a new Lighthouse password. It expires in an hour.\n\n{}\n\nIf you didn't ask for this, you can ignore this email.",
                    link
                );
                if let Err(e) = send_email(recipient, "Reset your password".to_string(), message).await {
                    eprintln!("Failed to send password reset email: {:?}", e);
                }
            });
        }
    }

    ok(json!({ "ok": true }))
}

#[derive(Deserialize)]
pub struct Auth_password_reset_body {
    pub token: Option<String>,
    pub password: Option<String>,
}

// Sets a new password from an emailed reset token, and signs out every device.
pub async fn auth_password_reset(Json(body): Json<Auth_password_reset_body>) -> Api_result {
    let token = required(body.token, "token")?;
    let password = required(body.password, "password")?;
    password_validation(&password).map_err(|message| Api_error::bad_request(&message))?;

    let mut db = crate::DB_POOL.get()?;

    let account_id: Option<String> = password_resets::table
    .filter(password_resets::id.eq(token_hash(&token)))
    .filter(password_resets::expires.gt(now_ms()))
    .select(password_resets::account_id)
    .first(&mut db)
    .optional()?;
    let account_id = account_id.ok_or(Api_error::bad_request("This reset link is invalid or has expired. Request a new one."))?;

    let password_hash = hash_password(password).await.map_err(|e| {
        eprintln!("{}", e);
        Api_error::internal("Something went wrong setting your password.")
    })?;

    db.transaction::<_, diesel::result::Error, _>(|db| {
        password_set(db, &account_id, &password_hash)?;
        diesel::delete(password_resets::table.filter(password_resets::account_id.eq(&account_id))).execute(db)?;
        devices_delete_all(db, &account_id, None)?;
        Ok(())
    })?;

    ok(json!({ "ok": true }))
}
