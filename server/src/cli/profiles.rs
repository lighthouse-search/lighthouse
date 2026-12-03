//! `lighthouse profiles clear` — drop cached Wikipedia profiles (globals/wikipedia.rs) from OpenSearch, so they're
//! looked up again: every one, or the ones for particular searches.

use anyhow::{anyhow, Context, Result};
use clap::{Args, Subcommand};

use crate::globals::wikipedia;

#[derive(Args)]
pub struct ProfilesArgs {
    #[command(subcommand)]
    pub command: ProfilesCommand,
}

#[derive(Subcommand)]
pub enum ProfilesCommand {
    /// Clear cached profiles: the ones for the searches given, or every one with --all.
    Clear(ClearArgs),
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct ClearArgs {
    /// Searches whose profiles to clear, e.g. "kendrick lamar". Matched like searches are (case and punctuation
    /// don't matter).
    pub queries: Vec<String>,
    /// Clear every cached profile.
    #[arg(long)]
    pub all: bool,
}

pub fn run(args: ProfilesArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("Failed to start the async runtime")?;
    match args.command {
        ProfilesCommand::Clear(args) if args.all => {
            let count = runtime.block_on(wikipedia::forget_all()).map_err(|e| anyhow!(e))?;
            println!("Cleared {count} cached profile(s)");
        }
        ProfilesCommand::Clear(args) => {
            for query in &args.queries {
                if runtime.block_on(wikipedia::forget(query)).map_err(|e| anyhow!(e))? {
                    println!("Cleared the profile for \"{query}\"");
                } else {
                    println!("No cached profile for \"{query}\"");
                }
            }
        }
    }
    Ok(())
}
