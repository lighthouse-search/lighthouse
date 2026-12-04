//! `lighthouse profiles` — the Wikipedia profiles beside search results (globals/wikipedia.rs): import them from a
//! Wikidata dump (globals/profile_import.rs), or clear cached ones so they're looked up again.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Subcommand};

use crate::globals::{profile_import, wikipedia};

#[derive(Args)]
pub struct ProfilesArgs {
    #[command(subcommand)]
    pub command: ProfilesCommand,
}

#[derive(Subcommand)]
pub enum ProfilesCommand {
    /// Import profiles for every person and group with an English Wikipedia article from a Wikidata JSON dump.
    Import(ImportArgs),
    /// Clear cached profiles: the ones for the searches given, or every one with --all.
    Clear(ClearArgs),
}

#[derive(Args)]
pub struct ImportArgs {
    /// latest-all.json.gz (or uncompressed .json) from https://dumps.wikimedia.org/wikidatawiki/entities/, or - to
    /// read it from stdin (e.g. `bzcat latest-all.json.bz2 | lighthouse profiles import -`).
    pub dump: PathBuf,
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
        ProfilesCommand::Import(args) => {
            if !profile_import::enabled() {
                eprintln!("Note: servers only use imported profiles with `import = true` under [profiles] in the config.");
            }
            let dump = open(&args.dump)?;
            let imported = runtime.block_on(profile_import::import(dump)).map_err(|e| anyhow!(e))?;
            println!(
                "Read {} items: imported {} profiles, removed {} no longer in the dump",
                imported.read, imported.kept, imported.removed
            );
        }
        ProfilesCommand::Clear(args) if args.all => {
            let count = runtime.block_on(wikipedia::forget_all()).map_err(|e| anyhow!(e))?;
            println!("Cleared {count} cached profile(s)");
            let expired = runtime.block_on(profile_import::expire(None)).map_err(|e| anyhow!(e))?;
            if expired > 0 {
                println!("Marked {expired} imported profile(s) to be refreshed");
            }
        }
        ProfilesCommand::Clear(args) => {
            for query in &args.queries {
                if runtime.block_on(wikipedia::forget(query)).map_err(|e| anyhow!(e))? {
                    println!("Cleared the profile for \"{query}\"");
                } else {
                    println!("No cached profile for \"{query}\"");
                }
                let expired = runtime.block_on(profile_import::expire(Some(&wikipedia::normalise(query)))).map_err(|e| anyhow!(e))?;
                if expired > 0 {
                    println!("Marked {expired} imported profile(s) named \"{query}\" to be refreshed");
                }
            }
        }
    }
    Ok(())
}

// The dump, unzipped if it ends in .gz. Dumps are huge, so it's read as it's unzipped, a line at a time.
fn open(path: &PathBuf) -> Result<Box<dyn BufRead>> {
    const BUFFER: usize = 1 << 20;
    if path.as_os_str() == "-" {
        return Ok(Box::new(BufReader::with_capacity(BUFFER, io::stdin())));
    }
    let file = File::open(path).with_context(|| format!("Couldn't open {}", path.display()))?;
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("gz") => Ok(Box::new(BufReader::with_capacity(BUFFER, flate2::read::MultiGzDecoder::new(file)))),
        Some("bz2") => bail!("Can't unzip .bz2 dumps; pipe them in instead: bzcat {} | lighthouse profiles import -", path.display()),
        _ => Ok(Box::new(BufReader::with_capacity(BUFFER, file))),
    }
}
