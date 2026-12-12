//! `lighthouse indices create` — creates Lighthouse's own OpenSearch indices (globals/indices.rs) with their mappings,
//! so the server's user only needs to read and write documents in them, e.g.
//!
//!   lighthouse indices create --username doadmin

use anyhow::{anyhow, Context, Result};
use clap::{Args, Subcommand};
use opensearch::OpenSearch;

use crate::globals::{indices, search};
use crate::ES;

#[derive(Args)]
pub struct IndicesArgs {
    #[command(subcommand)]
    pub command: IndicesCommand,
}

#[derive(Subcommand)]
pub enum IndicesCommand {
    /// Create any of them that are missing, with their mappings. Ones that are already there are left as they are.
    Create(CreateArgs),
}

#[derive(Args)]
pub struct CreateArgs {
    /// Create them as this user (e.g. the cluster's admin), prompting for its password, instead of the config's.
    #[arg(long)]
    pub username: Option<String>,
}

pub fn run(args: IndicesArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("Failed to start the async runtime")?;
    match args.command {
        IndicesCommand::Create(args) => {
            let admin;
            let client: &OpenSearch = match args.username {
                Some(username) => {
                    let password = rpassword::prompt_password(format!("Password for {username}: ")).context("Couldn't read the password")?;
                    admin = search::client_as(username, password);
                    &admin
                }
                None => &ES,
            };
            for index in indices::all() {
                let created = runtime.block_on(index.create(client)).map_err(|e| anyhow!(e))?;
                println!("{}: {}", index.name, if created { "created" } else { "already there" });
            }
        }
    }
    Ok(())
}
