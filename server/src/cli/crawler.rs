//! `lighthouse crawler ...` — crawler keys, and setting up and running a
//! crawler VPS.
//!
//! On the Lighthouse server: `keygen <id>` makes a crawler's keypair, adds its
//! public key to the config as a [[crawler]], and writes the private key to a
//! file to copy onto the VPS.
//!
//! On the crawler VPS: `install` installs Docker (Debian/Ubuntu), pulls the
//! crawl image and installs the agent (`run`, see crawler_agent.rs) as a
//! systemd service; `setup` stores the server URL, crawler id and private key.
//! Whichever runs second starts the agent. Self-contained: it needs nothing but
//! the binary. Cross-platform apart from Docker installation and the service,
//! which are Linux-only (elsewhere, run `lighthouse crawler run` yourself).

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Subcommand};
use url::Url;

use super::crawler_agent::{self, AgentConfig};
use super::system;
use crate::globals::crawl_token;
use crate::structs::Config;

// Embedded at compile time so `lighthouse crawler setup` needs nothing but the
// binary itself.
const ENV_EXAMPLE: &str = include_str!("../../assets/crawler.env.example");
const DEFAULT_IMAGE: &str = "ghcr.io/lighthouse-search/lighthouse-crawler:latest";
// Name of the systemd unit `setup` installs on Linux.
const SERVICE: &str = "lighthouse-crawler";

#[derive(Args)]
pub struct CrawlerArgs {
    #[command(subcommand)]
    pub action: CrawlerAction,
}

#[derive(Subcommand)]
pub enum CrawlerAction {
    /// (On the Lighthouse server) Generate a crawler's keypair and add its public key to the config.
    Keygen(KeygenArgs),
    /// (On the crawler VPS) Install Docker, pull the crawl image, and install the agent as a service.
    Install,
    /// (On the crawler VPS) Store the server URL, crawler id and private key, and start the agent.
    Setup(SetupArgs),
    /// Run the crawler agent in the foreground (what the service runs).
    Run(RunArgs),
    /// Start (or restart) the crawler agent service.
    Start,
    /// Stop the crawler agent service (and its containers).
    Stop,
    /// Show the crawler agent service's status.
    Status,
    /// Follow the crawler agent's logs (Ctrl-C to exit).
    Logs,
}

#[derive(Args)]
pub struct KeygenArgs {
    /// Crawler id, e.g. `vps-1` (A-Z, a-z, 0-9, '-', '_', '.').
    pub id: String,
    /// Where to write the private key (default: ./<id>.key). Copy it to the crawler VPS, then delete it here.
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Args)]
pub struct RunArgs {
    /// Crawl container image for this run, instead of CRAWLER_IMAGE from .env (which `setup --image` sets).
    #[arg(long)]
    pub image: Option<String>,
}

#[derive(Args)]
pub struct SetupArgs {
    /// Lighthouse server URL the crawler pulls jobs from (e.g. https://lighthouse.example.com).
    #[arg(long, env = "LIGHTHOUSE_HOST")]
    pub host: Option<String>,
    /// This crawler's id, as given to `lighthouse crawler keygen`.
    #[arg(long, env = "CRAWLER_ID")]
    pub id: Option<String>,
    /// File holding this crawler's private key, from `lighthouse crawler keygen`. Prompted for if not given.
    #[arg(long)]
    pub key_file: Option<PathBuf>,
    /// Number of crawl containers to run at once.
    #[arg(long, env = "CRAWLER_CONCURRENCY")]
    pub concurrency: Option<u32>,
    /// Seconds to wait before asking for more work when the queue is empty.
    #[arg(long, env = "CRAWLER_INTERVAL")]
    pub interval: Option<u32>,
    /// Crawl container image.
    #[arg(long, env = "CRAWLER_IMAGE")]
    pub image: Option<String>,
}

pub fn run(args: CrawlerArgs, config_path: Option<&str>) -> Result<()> {
    match args.action {
        CrawlerAction::Keygen(a) => keygen(a, config_path),
        CrawlerAction::Install => install(),
        CrawlerAction::Setup(a) => setup(a),
        CrawlerAction::Run(a) => {
            let mut config = agent_config(&state_dir())?;
            if let Some(image) = a.image {
                config.image = image;
            }
            crawler_agent::run(config)
        }
        CrawlerAction::Start => service(&["restart", SERVICE]),
        CrawlerAction::Stop => service(&["stop", SERVICE]),
        CrawlerAction::Status => service(&["status", "--no-pager", SERVICE]),
        CrawlerAction::Logs => journal(),
    }
}

// --- keygen (Lighthouse server side) ----------------------------------------

fn keygen(args: KeygenArgs, config_path: Option<&str>) -> Result<()> {
    crawl_token::crawler_id_validation(&args.id).map_err(|message| anyhow!(message))?;

    // Check the config first, so a duplicate id doesn't leave a stray key file behind.
    let config_text = match config_path {
        Some(path) => {
            let text = std::fs::read_to_string(path).with_context(|| format!("Couldn't read config file \"{path}\""))?;
            let config: Config = toml::from_str(&text).with_context(|| format!("Couldn't parse config file \"{path}\""))?;
            if config.crawler.iter().any(|crawler| crawler.id == args.id) {
                bail!("There's already a [[crawler]] with id \"{}\" in {path}. Remove it first to replace its key.", args.id);
            }
            Some(text)
        }
        None => None,
    };

    let key = crawl_token::generate_signing_key();
    let public_key = crawl_token::public_key_base64(&key);
    let out = args.out.unwrap_or_else(|| PathBuf::from(format!("{}.key", args.id)));
    write_private_file(&out, &format!("{}\n", crawl_token::signing_key_to_base64(&key)), false)?;
    println!("==> Wrote the private key for crawler \"{}\" to {}", args.id, out.display());

    let entry = format!(
        "\n# Crawler VPS \"{id}\", from `lighthouse crawler keygen`.\n[[crawler]]\nid = \"{id}\"\npublic_key = \"{public_key}\"\n",
        id = args.id
    );
    match (config_path, config_text) {
        (Some(path), Some(mut text)) => {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&entry);
            std::fs::write(path, text).with_context(|| format!("Couldn't write config file \"{path}\""))?;
            println!("==> Added its public key to {path} (restart the server to pick it up)");
        }
        _ => println!(
            "==> No config file given (config=<path>), so add this to the server's config yourself and restart it:\n{entry}"
        ),
    }

    println!(
        "\nOn the crawler VPS, with {file} copied over:\n\n  \
         sudo lighthouse crawler install\n  \
         sudo lighthouse crawler setup --host <lighthouse url> --id {id} --key-file {file}\n\n\
         Then delete {file} here. To revoke the crawler, remove its [[crawler]] from the config.",
        id = args.id,
        file = out.display()
    );
    Ok(())
}

// --- install (crawler VPS side) ---------------------------------------------

fn install() -> Result<()> {
    // 1. Docker (may re-exec under sudo on Linux if a install is needed), and root for the service.
    system::ensure_docker()?;
    system::require_root()?;

    // 2. The state dir, and the old compose crawler out of the way.
    let dir = ensure_state_dir()?;
    retire_compose_project(&dir);

    // 3. The crawl image (CRAWLER_IMAGE from .env, if `setup --image` set one), and the agent service.
    let image = read_env_value(&dir.join(".env"), "CRAWLER_IMAGE").filter(|i| !i.is_empty()).unwrap_or(DEFAULT_IMAGE.to_string());
    println!("==> Pulling crawler image {image}...");
    system::run("docker", &["pull", &image])?;
    install_service(&dir)?;

    if agent_config(&dir).is_err() {
        println!(
            "\n==> Installed. Now configure the crawler, which starts it:\n\n  \
             lighthouse crawler setup --host <lighthouse url> --id <id> --key-file <id>.key\n"
        );
        return Ok(());
    }
    start_agent(&dir)
}

// --- setup (crawler VPS side) -----------------------------------------------

fn setup(args: SetupArgs) -> Result<()> {
    // Root for /etc/lighthouse/crawler on Linux.
    system::require_root()?;
    let dir = ensure_state_dir()?;
    let env_path = dir.join(".env");

    // 1. The server and crawler id: flag/env, otherwise an interactive prompt. What's already in .env isn't used, so
    //    a stale value from an earlier setup can't sneak in.
    let host = resolve(args.host, "Lighthouse server URL (e.g. https://lighthouse.example.com): ")?
        .context("The Lighthouse server URL is required — pass --host or set LIGHTHOUSE_HOST")?;
    let host = parse_host(&host)?.as_str().trim_end_matches('/').to_string();
    let id = resolve(args.id, "Crawler id (from `lighthouse crawler keygen`): ")?
        .context("The crawler id is required — pass --id or set CRAWLER_ID")?;
    crawl_token::crawler_id_validation(&id).map_err(|message| anyhow!(message))?;

    // 2. The private key: --key-file > LIGHTHOUSE_CRAWLER_KEY > the one already installed > hidden prompt.
    let key_path = dir.join("crawler.key");
    let key = match (args.key_file, std::env::var("LIGHTHOUSE_CRAWLER_KEY").ok()) {
        (Some(file), _) => Some(std::fs::read_to_string(&file).with_context(|| format!("Couldn't read {}", file.display()))?),
        (None, Some(key)) => Some(key),
        (None, None) if key_path.exists() => None,
        (None, None) if std::io::stdin().is_terminal() => Some(rpassword::prompt_password("Crawler private key (from `lighthouse crawler keygen`): ").context("Couldn't read the key")?),
        (None, None) => bail!("No crawler key — pass --key-file or set LIGHTHOUSE_CRAWLER_KEY"),
    };
    if let Some(key) = key {
        let key = crawl_token::signing_key_from_base64(&key).map_err(|message| anyhow!(message))?;
        write_private_file(&key_path, &format!("{}\n", crawl_token::signing_key_to_base64(&key)), true)?;
    }
    let key = read_key(&key_path)?;

    // 3. Write resolved config back into .env.
    write_env_value(&env_path, "LIGHTHOUSE_HOST", &host)?;
    write_env_value(&env_path, "CRAWLER_ID", &id)?;
    if let Some(c) = args.concurrency {
        write_env_value(&env_path, "CRAWLER_CONCURRENCY", &c.to_string())?;
    }
    if let Some(i) = args.interval {
        write_env_value(&env_path, "CRAWLER_INTERVAL", &i.to_string())?;
    }
    if let Some(image) = &args.image {
        write_env_value(&env_path, "CRAWLER_IMAGE", image)?;
    }
    println!("==> Configured crawler \"{id}\" for {host}");
    println!("    Its public key is {} — it must match the [[crawler]] in the server's config.", crawl_token::public_key_base64(&key));

    // 4. Start the agent, if `install` has been run.
    if !cfg!(target_os = "linux") {
        println!("\n==> Configured. The agent service is Linux-only, so start it with `lighthouse crawler run`.\n");
        return Ok(());
    }
    if !system::docker_ready() || !service_installed() {
        println!(
            "\n==> Configured. Now install Docker and the agent service, which starts it:\n\n  \
             lighthouse crawler install\n"
        );
        return Ok(());
    }
    if let Some(image) = &args.image {
        println!("==> Pulling crawler image {image}...");
        system::run("docker", &["pull", image])?;
    }
    start_agent(&dir)
}

// (Re)starts the agent service once it's both installed and configured.
fn start_agent(dir: &Path) -> Result<()> {
    println!("==> Starting the crawler agent ({SERVICE}.service)...");
    service(&["restart", SERVICE])?;
    let shown = dir.display();
    println!(
        "\n==> Done. The crawler agent is running.\n\n  \
         Status:  lighthouse crawler status\n  \
         Logs:    lighthouse crawler logs\n  \
         Stop:    lighthouse crawler stop\n  \
         Config:  {shown}/.env  (edit, then `lighthouse crawler start`)\n"
    );
    Ok(())
}

fn resolve(flag: Option<String>, question: &str) -> Result<Option<String>> {
    let mut value = flag.filter(|v| !v.trim().is_empty());
    if value.is_none() && std::io::stdin().is_terminal() {
        value = prompt(question)?.filter(|v| !v.trim().is_empty());
    }
    Ok(value.map(|v| v.trim().to_string()))
}

// The agent's settings from the state dir's .env and crawler.key.
fn agent_config(dir: &Path) -> Result<AgentConfig> {
    let env_path = dir.join(".env");
    let get = |key: &str| read_env_value(&env_path, key).filter(|v| !v.is_empty());
    let number = |key: &str, default: u64| -> Result<u64> {
        get(key).map(|v| v.parse::<u64>().with_context(|| format!("{key} in {} isn't a number", env_path.display())))
            .unwrap_or(Ok(default))
    };

    let host = get("LIGHTHOUSE_HOST").context("LIGHTHOUSE_HOST isn't configured — run `lighthouse crawler setup` first")?;
    let crawler_id = get("CRAWLER_ID").context("CRAWLER_ID isn't configured — run `lighthouse crawler setup` first")?;
    Ok(AgentConfig {
        host: parse_host(&host).with_context(|| format!("fix LIGHTHOUSE_HOST in {}", env_path.display()))?,
        crawler_id,
        key: read_key(&dir.join("crawler.key"))?,
        concurrency: number("CRAWLER_CONCURRENCY", 3)?.max(1) as u32,
        interval: Duration::from_secs(number("CRAWLER_INTERVAL", 15)?),
        timeout: Duration::from_secs(number("CRAWLER_TIMEOUT", 120)?),
        image: get("CRAWLER_IMAGE").unwrap_or(DEFAULT_IMAGE.to_string()),
    })
}

// The server URL as a base the API paths are joined onto (so with a trailing slash). A bare hostname
// ("lighthouse.example.com") means https.
fn parse_host(host: &str) -> Result<Url> {
    let trimmed = host.trim().trim_end_matches('/');
    let with_scheme = if trimmed.contains("://") { trimmed.to_string() } else { format!("https://{trimmed}") };
    let url = Url::parse(&format!("{with_scheme}/"))
        .with_context(|| format!("LIGHTHOUSE_HOST \"{host}\" isn't a URL"))?;
    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("LIGHTHOUSE_HOST must be an http(s) URL");
    }
    Ok(url)
}

fn read_key(path: &Path) -> Result<ed25519_dalek::SigningKey> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("Couldn't read the crawler key at {} — run `lighthouse crawler setup` first", path.display()))?;
    crawl_token::signing_key_from_base64(&text).map_err(|message| anyhow!(message))
}

// Writes a file only its owner can read. Refuses to overwrite unless `overwrite`.
fn write_private_file(path: &Path, contents: &str, overwrite: bool) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).with_context(|| format!("Couldn't create {} (does it already exist?)", path.display()))?;
    file.write_all(contents.as_bytes()).with_context(|| format!("Couldn't write {}", path.display()))
}

/// Create the state dir (if needed) and seed .env from the template if absent,
/// so we never clobber the user's config. Returns the dir.
fn ensure_state_dir() -> Result<PathBuf> {
    let dir = state_dir();
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("creating crawler dir {}", dir.display()))?;

    let env_path = dir.join(".env");
    if !env_path.exists() {
        std::fs::write(&env_path, ENV_EXAMPLE).context("writing .env")?;
    }
    Ok(dir)
}

/// Earlier versions ran the crawler as a long-lived Docker Compose project,
/// which can't authenticate any more; take it down if it's still there.
fn retire_compose_project(dir: &Path) {
    let compose_file = dir.join("docker-compose.yml");
    if !compose_file.exists() {
        return;
    }
    println!("==> Removing the old Docker Compose crawler...");
    let compose = compose_file.to_string_lossy();
    let env_file = dir.join(".env");
    let env_file = env_file.to_string_lossy();
    if let Err(e) = system::run("docker", &["compose", "-f", &compose, "--env-file", &env_file, "down"]) {
        eprintln!("[warn] couldn't stop the old compose project: {e:#}");
    }
    let _ = std::fs::remove_file(&compose_file);
}

// --- the agent service (systemd, Linux only) --------------------------------

#[cfg(target_os = "linux")]
fn install_service(dir: &Path) -> Result<()> {
    let exe = std::env::current_exe().context("could not resolve own path")?;
    let unit = format!(
        "# Written by `lighthouse crawler setup`.\n\
         [Unit]\n\
         Description=Lighthouse crawler agent\n\
         After=docker.service network-online.target\n\
         Wants=network-online.target\n\
         Requires=docker.service\n\
         \n\
         [Service]\n\
         Environment=LIGHTHOUSE_CRAWLER_DIR={dir}\n\
         ExecStart={exe} crawler run\n\
         Restart=always\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        dir = dir.display(),
        exe = exe.display()
    );
    std::fs::write(unit_path(), unit).context("writing the systemd unit")?;
    system::run("systemctl", &["daemon-reload"])?;
    system::run("systemctl", &["enable", SERVICE])?;
    println!("==> Installed {SERVICE}.service");
    Ok(())
}

#[cfg(target_os = "linux")]
fn unit_path() -> String {
    format!("/etc/systemd/system/{SERVICE}.service")
}

#[cfg(target_os = "linux")]
fn service_installed() -> bool {
    Path::new(&unit_path()).exists()
}

#[cfg(not(target_os = "linux"))]
fn install_service(_dir: &Path) -> Result<()> {
    bail!("Docker and the image are ready, but running the agent as a service is Linux-only. Once configured (`lighthouse crawler setup`), run `lighthouse crawler run` to start it.")
}

#[cfg(not(target_os = "linux"))]
fn service_installed() -> bool {
    false
}

#[cfg(target_os = "linux")]
fn service(args: &[&str]) -> Result<()> {
    system::run("systemctl", args)
}

#[cfg(target_os = "linux")]
fn journal() -> Result<()> {
    system::run("journalctl", &["-u", SERVICE, "-f", "-n", "100"])
}

#[cfg(not(target_os = "linux"))]
fn service(_args: &[&str]) -> Result<()> {
    bail!("The crawler service is Linux-only; run `lighthouse crawler run` instead.")
}

#[cfg(not(target_os = "linux"))]
fn journal() -> Result<()> {
    service(&[])
}

/// Where the crawler's config and key live. Overridable via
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
