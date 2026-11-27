//! `lighthouse crawler ...` — set up and run the page crawler via Docker
//! Compose. The Rust port of crawling/deploy/setup.sh, but self-contained: the
//! compose project and env template are embedded in the binary, so it works on
//! a bare host with no source checkout. Cross-platform (Linux/macOS/Windows);
//! the only platform-specific bit (auto-installing Docker) lives in `system`.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Args, Subcommand};

use super::system;

// Embedded at compile time so `lighthouse crawler setup` needs nothing but the
// binary itself.
const COMPOSE_YML: &str = include_str!("../../assets/crawler-compose.yml");
const ENV_EXAMPLE: &str = include_str!("../../assets/crawler.env.example");

#[derive(Args)]
pub struct CrawlerArgs {
    #[command(subcommand)]
    pub action: CrawlerAction,
}

#[derive(Subcommand)]
pub enum CrawlerAction {
    /// Install Docker (Debian/Ubuntu), write the compose project, and start crawling.
    Setup(SetupArgs),
    /// Start (or restart) the crawler containers.
    Start,
    /// Stop and remove the crawler containers.
    Stop,
    /// Show crawler container status.
    Status,
    /// Follow crawler logs (Ctrl-C to exit).
    Logs,
}

#[derive(Args)]
pub struct SetupArgs {
    /// Lighthouse server URL the crawler pulls jobs from (e.g. https://lighthouse.example.com).
    #[arg(long, env = "LIGHTHOUSE_HOST")]
    pub host: Option<String>,
    /// Number of concurrent crawl loops.
    #[arg(long, env = "CRAWLER_REPLICAS")]
    pub replicas: Option<u32>,
    /// Seconds between crawl iterations within a loop.
    #[arg(long, env = "CRAWLER_INTERVAL")]
    pub interval: Option<u32>,
}

pub fn run(args: CrawlerArgs) -> Result<()> {
    match args.action {
        CrawlerAction::Setup(a) => setup(a),
        CrawlerAction::Start => {
            let dir = ensure_project()?;
            require_env(&dir)?;
            compose(&dir, &["up", "-d", "--remove-orphans"])
        }
        CrawlerAction::Stop => compose(&ensure_project()?, &["down"]),
        CrawlerAction::Status => compose(&ensure_project()?, &["ps"]),
        CrawlerAction::Logs => compose(&ensure_project()?, &["logs", "-f", "--tail", "100"]),
    }
}

fn setup(args: SetupArgs) -> Result<()> {
    // 1. Docker (may re-exec under sudo on Linux if a install is needed).
    system::ensure_docker()?;

    // 2. Materialise the compose project + config next to it.
    let dir = ensure_project()?;
    let env_path = dir.join(".env");

    // 3. Resolve LIGHTHOUSE_HOST: flag/env > existing .env > interactive prompt.
    let mut host = args
        .host
        .or_else(|| read_env_value(&env_path, "LIGHTHOUSE_HOST"))
        .filter(|h| !h.trim().is_empty());

    if host.is_none() && std::io::stdin().is_terminal() {
        host = prompt("Lighthouse server URL (e.g. https://lighthouse.example.com): ")?
            .filter(|h| !h.trim().is_empty());
    }
    let host = host.context(
        "LIGHTHOUSE_HOST is required — pass --host, set the env var, or put it in .env",
    )?;
    let host = host.trim().trim_end_matches('/').to_string();

    // 4. Write resolved config back into .env.
    write_env_value(&env_path, "LIGHTHOUSE_HOST", &host)?;
    if let Some(r) = args.replicas {
        write_env_value(&env_path, "CRAWLER_REPLICAS", &r.to_string())?;
    }
    if let Some(i) = args.interval {
        write_env_value(&env_path, "CRAWLER_INTERVAL", &i.to_string())?;
    }
    println!("==> Configured LIGHTHOUSE_HOST={host}");

    // 5. Pull the image and launch.
    println!("==> Pulling crawler image...");
    compose(&dir, &["pull"])?;
    println!("==> Starting crawler...");
    compose(&dir, &["up", "-d", "--remove-orphans"])?;

    let shown = dir.display();
    println!(
        "\n==> Done. The crawler is running.\n\n  \
         Status:  lighthouse crawler status\n  \
         Logs:    lighthouse crawler logs\n  \
         Stop:    lighthouse crawler stop\n  \
         Config:  {shown}/.env  (edit, then `lighthouse crawler start`)\n"
    );
    Ok(())
}

/// Write the embedded compose file + env template into the state dir (creating
/// it if needed) and return the path. The compose file is always refreshed so
/// upgrading the binary upgrades the project; .env is only seeded if absent so
/// we never clobber the user's config.
fn ensure_project() -> Result<PathBuf> {
    let dir = state_dir();
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("creating crawler dir {}", dir.display()))?;

    std::fs::write(dir.join("docker-compose.yml"), COMPOSE_YML)
        .context("writing docker-compose.yml")?;

    let env_path = dir.join(".env");
    if !env_path.exists() {
        std::fs::write(&env_path, ENV_EXAMPLE).context("writing .env")?;
    }
    Ok(dir)
}

/// Where the crawler compose project lives. Overridable via
/// `LIGHTHOUSE_CRAWLER_DIR`. Defaults to a per-user config dir; on Linux as
/// root we use /etc so it's stable across `sudo` invocations.
fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("LIGHTHOUSE_CRAWLER_DIR") {
        return PathBuf::from(dir);
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Path::new(&appdata).join("lighthouse").join("crawler");
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        // Root on Linux → system location, stable across sudo.
        #[cfg(target_os = "linux")]
        if std::env::var_os("HOME").is_none() || is_root_unix() {
            return PathBuf::from("/etc/lighthouse/crawler");
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Path::new(&xdg).join("lighthouse").join("crawler");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Path::new(&home).join(".config").join("lighthouse").join("crawler");
        }
    }

    // Last resort: a dir next to the current working directory.
    PathBuf::from("lighthouse-crawler")
}

#[cfg(target_os = "linux")]
fn is_root_unix() -> bool {
    extern "C" {
        #[link_name = "geteuid"]
        fn geteuid() -> u32;
    }
    unsafe { geteuid() == 0 }
}

/// Fail early with a friendly message if LIGHTHOUSE_HOST hasn't been set yet.
fn require_env(dir: &Path) -> Result<()> {
    let set = read_env_value(&dir.join(".env"), "LIGHTHOUSE_HOST")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    if !set {
        bail!("LIGHTHOUSE_HOST isn't configured — run `lighthouse crawler setup` first");
    }
    Ok(())
}

/// Invoke `docker compose` against the project, inheriting stdio.
fn compose(dir: &Path, extra: &[&str]) -> Result<()> {
    let compose_file = dir.join("docker-compose.yml");
    let env_file = dir.join(".env");
    let compose_file = compose_file.to_string_lossy();
    let env_file = env_file.to_string_lossy();

    let mut args = vec!["compose", "-f", &compose_file, "--env-file", &env_file];
    args.extend_from_slice(extra);
    system::run("docker", &args)
}

// --- tiny .env reader/writer (KEY=VALUE lines) ------------------------------

fn read_env_value(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let prefix = format!("{key}=");
    text.lines()
        .find_map(|l| l.trim().strip_prefix(&prefix))
        .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
}

/// Replace `KEY=...` in-place, or append it if missing. Creates the file if it
/// doesn't exist.
fn write_env_value(path: &Path, key: &str, value: &str) -> Result<()> {
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    let prefix = format!("{key}=");

    if text.lines().any(|l| l.trim_start().starts_with(&prefix)) {
        text = text
            .lines()
            .map(|l| {
                if l.trim_start().starts_with(&prefix) {
                    format!("{key}={value}")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !text.ends_with('\n') {
            text.push('\n');
        }
    } else {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("{key}={value}\n"));
    }

    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

fn prompt(message: &str) -> Result<Option<String>> {
    print!("{message}");
    std::io::stdout().flush().ok();
    let mut line = String::new();
    let n = std::io::stdin().read_line(&mut line).context("reading stdin")?;
    if n == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim().to_string()))
}
