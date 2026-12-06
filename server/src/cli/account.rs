//! `lighthouse create-account` / `lighthouse reset-password` / `lighthouse set-admin` — account admin
//! from the command line, using the same config and database as the server.

use anyhow::{anyhow, bail, Context, Result};
use clap::Args;
use diesel::prelude::*;
use diesel::MysqlConnection;

use crate::globals::auth::*;
use crate::structs::*;
use crate::tables::*;

#[derive(Args)]
pub struct CreateAccountArgs {
    pub email: String,
    /// Display name.
    #[arg(long)]
    pub name: Option<String>,
    /// Generate a random password and print it, instead of prompting for one.
    #[arg(long)]
    pub generate: bool,
    /// Make the account an admin (it can use the admin APIs).
    #[arg(long)]
    pub admin: bool,
}

#[derive(Args)]
pub struct ResetPasswordArgs {
    pub email: String,
    /// Generate a random password and print it, instead of prompting for one.
    #[arg(long)]
    pub generate: bool,
}

#[derive(Args)]
pub struct SetAdminArgs {
    pub email: String,
    /// Take admin away instead.
    #[arg(long)]
    pub remove: bool,
}

// A new password: generated (and printed by the caller), or typed twice without echoing.
fn read_new_password(generate: bool) -> Result<String> {
    if generate {
        return Ok(generate_token());
    }
    let password = rpassword::prompt_password("New password: ").context("Couldn't read the password")?;
    password_validation(&password).map_err(|message| anyhow!(message))?;
    let confirm = rpassword::prompt_password("Confirm new password: ").context("Couldn't read the password")?;
    if password != confirm {
        bail!("The passwords don't match.");
    }
    Ok(password)
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Runtime::new().context("Failed to start the async runtime")
}

pub fn create(args: CreateAccountArgs) -> Result<()> {
    let password = read_new_password(args.generate)?;
    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;
    let account = runtime()?.block_on(create_account(&mut db, &args.email, args.name, password.clone())).map_err(|e| match e {
        NewAccountError::Invalid(message) | NewAccountError::Taken(message) | NewAccountError::Failed(message) => anyhow!(message)
    })?;

    println!("Created {}, id {}", account.email.clone().unwrap_or_default(), account.id);
    if args.generate {
        println!("Password: {}", password);
    }
    if args.admin {
        account_admin_set(&mut db, &account.id, true).context("Created the account, but couldn't make it an admin")?;
        println!("It's an admin.");
    }
    Ok(())
}

fn account_admin_set(db: &mut MysqlConnection, account_id: &str, admin: bool) -> QueryResult<usize> {
    diesel::update(accounts::table.filter(accounts::id.eq(account_id)))
    .set(accounts::admin.eq(admin))
    .execute(db)
}

pub fn set_admin(args: SetAdminArgs) -> Result<()> {
    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;

    let account_id: String = accounts::table
    .filter(accounts::email.eq(normalise_email(&args.email)))
    .select(accounts::id)
    .first(&mut db)
    .optional()
    .context("Database error")?
    .ok_or(anyhow!("No account found for \"{}\".", args.email))?;

    account_admin_set(&mut db, &account_id, !args.remove).context("Database error")?;
    if args.remove {
        println!("{} (id {}) is no longer an admin.", args.email, account_id);
    } else {
        println!("{} (id {}) is now an admin.", args.email, account_id);
    }
    Ok(())
}

pub fn reset_password(args: ResetPasswordArgs) -> Result<()> {
    let mut db = crate::DB_POOL.get().context("Couldn't connect to the database")?;

    let account: Accounts = accounts::table
    .filter(accounts::email.eq(normalise_email(&args.email)))
    .select(accounts::all_columns)
    .first(&mut db)
    .optional()
    .context("Database error")?
    .ok_or(anyhow!("No account found for \"{}\".", args.email))?;

    println!("Account: {}, id {}", account.email.clone().unwrap_or("no email".to_string()), account.id);

    let password = read_new_password(args.generate)?;
    let password_hash = runtime()?.block_on(hash_password(password.clone())).map_err(|e| anyhow!(e.to_string()))?;

    let signed_out = db.transaction::<usize, diesel::result::Error, _>(|db| {
        password_set(db, &account.id, &password_hash)?;
        diesel::delete(password_resets::table.filter(password_resets::account_id.eq(&account.id))).execute(db)?;
        devices_delete_all(db, &account.id, None)
    }).context("Database error")?;

    println!("Password set. Signed out of {} device(s).", signed_out);
    if args.generate {
        println!("New password: {}", password);
    }
    Ok(())
}
