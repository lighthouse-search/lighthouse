//! `lighthouse crawler run` — the agent on a crawler VPS.
//!
//! It claims jobs from the Lighthouse server's crawl queue (signing with this
//! VPS's [[crawler]] key), and for each one mints a crawl token locked to the
//! job's site and starts a brand-new, locked-down crawl container with it. The
//! container renders the page, sends what it found straight back to the server
//! with the token, and is thrown away. Containers never see the VPS key, and
//! no container is reused for a second site, so a page that compromises one
//! can only affect what's indexed for its own site (see globals/crawl_token.rs).
//! Containers can't reach the VPS, its private network or other containers
//! either (see crawler_network.rs).

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use ed25519_dalek::SigningKey;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use url::Url;

use crate::globals::auth::CRAWLER_KEYID_PREFIX;
use crate::globals::crawl_token::{self, CrawlClaims};
use crate::globals::http_signature;

use super::crawler_network::{self, Isolation};

// Every container the agent starts carries this label (value: the crawler id), so leftovers from a crash can be
// found and removed.
const CONTAINER_LABEL: &str = "lighthouse.crawler";
// How long a token outlives the container's own time limit, for the request back to the server.
const TOKEN_GRACE_SECS: u64 = 60;

pub struct AgentConfig {
    pub host: Url,
    pub crawler_id: String,
    pub key: SigningKey,
    pub concurrency: u32,
    pub interval: Duration,
    pub timeout: Duration,
    pub image: String,
}

struct Job {
    id: i64,
    url: String,
    // [crawl] user_agent from the server's config, if it sets one.
    user_agent: Option<String>,
}

pub fn run(config: AgentConfig) -> Result<()> {
    tokio::runtime::Runtime::new()
        .context("Failed to start the async runtime")?
        .block_on(run_async(config))
}

async fn run_async(config: AgentConfig) -> Result<()> {
    let config = Arc::new(config);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("LighthouseCrawlerAgent/", env!("CARGO_PKG_VERSION")))
        .build()
        .context("Failed to build the HTTP client")?;

    remove_containers(&config.crawler_id).await;
    pull_image(&config.image).await;
    let isolation = Arc::new(Isolation::setup(&config.host).await?);
    println!(
        "==> Crawler \"{}\" pulling jobs from {} with {} concurrent container(s) of {}",
        config.crawler_id, config.host, config.concurrency, config.image
    );

    let mut workers = tokio::task::JoinSet::new();
    for worker in 0..config.concurrency {
        workers.spawn(work(worker, config.clone(), client.clone(), isolation.clone()));
    }

    shutdown_signal().await;
    println!("==> Stopping: removing crawl containers...");
    workers.abort_all();
    remove_containers(&config.crawler_id).await;
    Ok(())
}

async fn work(worker: u32, config: Arc<AgentConfig>, client: reqwest::Client, isolation: Arc<Isolation>) {
    loop {
        // Don't claim a job we can't safely crawl.
        if let Err(e) = isolation.ensure().await {
            eprintln!("[worker {worker}] {e:#}");
            tokio::time::sleep(config.interval).await;
            continue;
        }
        match claim(&config, &client).await {
            Ok(Some(job)) => {
                if let Err(e) = crawl(&config, &job).await {
                    eprintln!("[job {}] {e:#}", job.id);
                }
            }
            Ok(None) => {
                log::debug!("[worker {worker}] no pending jobs; asking again in {}s", config.interval.as_secs());
                tokio::time::sleep(config.interval).await
            }
            Err(e) => {
                eprintln!("[worker {worker}] couldn't claim a job: {e:#}");
                tokio::time::sleep(config.interval).await;
            }
        }
    }
}

// Claims the next URL from the queue with a request signed by the crawler key.
async fn claim(config: &AgentConfig, client: &reqwest::Client) -> Result<Option<Job>> {
    let url = config.host.join("api/native-v1/crawler/queue").context("Bad LIGHTHOUSE_HOST")?;
    let authority = match url.port() {
        Some(port) => format!("{}:{}", url.host_str().unwrap_or_default(), port),
        None => url.host_str().unwrap_or_default().to_string(),
    };
    let signed = http_signature::sign_request(
        &config.key,
        &format!("{CRAWLER_KEYID_PREFIX}{}", config.crawler_id),
        "GET",
        &authority,
        url.path(),
        url.query(),
        b"",
    );

    let response = client
        .get(url)
        .header("Signature-Input", signed.signature_input)
        .header("Signature", signed.signature)
        .send()
        .await
        .context("Request to the crawl queue failed")?;
    let status = response.status();
    log::trace!("crawl queue responded {status}");
    let body: serde_json::Value = response.json().await.context("The crawl queue didn't return JSON")?;
    if !status.is_success() {
        bail!("the crawl queue returned {status}: {}", body["message"].as_str().unwrap_or("no message"));
    }

    let Some(item) = body["data"].as_array().and_then(|data| data.first()) else {
        return Ok(None);
    };
    let id = item["id"].as_i64().context("Crawl job without an id")?;
    let url = item["url"].as_str().context("Crawl job without a url")?.to_string();
    log::debug!("claimed job {id}: {url}");
    // Control characters would break the header; ignore a user agent with any.
    let user_agent = body["user_agent"].as_str()
        .map(str::trim)
        .filter(|ua| !ua.is_empty() && !ua.chars().any(char::is_control))
        .map(str::to_string);
    Ok(Some(Job { id, url, user_agent }))
}

// Starts a fresh container for one job with a token locked to the job's site, and waits for it (killing it if it
// runs over the time limit). `--rm` throws the container away afterwards.
async fn crawl(config: &AgentConfig, job: &Job) -> Result<()> {
    let site = crawl_token::site_of(&job.url).with_context(|| format!("{} isn't an http(s) URL, skipping", job.url))?;
    let now = (crate::global::get_timestamp() / 1000) as i64;
    let token = crawl_token::mint(&config.key, &CrawlClaims {
        crawler: config.crawler_id.clone(),
        site: site.clone(),
        job: job.id,
        iat: now,
        exp: now + (config.timeout.as_secs() + TOKEN_GRACE_SECS) as i64,
    });

    let name = format!("lighthouse-crawl-{}-{}", config.crawler_id, job.id);
    let (container_host, local_server) = container_host(&config.host);
    println!("[job {}] crawling {} in {name}", job.id, job.url);

    let mut child = Command::new("docker")
        .args(["run", "--rm", "--name", &name])
        .args(["--label", &format!("{CONTAINER_LABEL}={}", config.crawler_id)])
        // Hostile workload: same isolation the old compose file had, plus a process limit, on the isolated network.
        .args(["--network", crawler_network::NETWORK])
        .args(["--read-only", "--security-opt", "no-new-privileges:true", "--cap-drop", "ALL"])
        .args(["--shm-size", "256m", "--cpus", "1", "--memory", "1g", "--pids-limit", "512"])
        .args(["--tmpfs", "/tmp:size=256m,mode=1777"])
        .args(["--tmpfs", "/home/crawler:size=256m,mode=0700,uid=10001,gid=10001"])
        .args(["--log-driver", "json-file", "--log-opt", "max-size=10m", "--log-opt", "max-file=3"])
        .args(["-e", "EXTENSION_DIR=/tmp/extension", "-e", "TMPDIR=/tmp"])
        .args(if local_server { vec!["--add-host", "host.docker.internal:host-gateway"] } else { vec![] })
        .args(["-e", &format!("lighthouse_host={}", container_host.as_str().trim_end_matches('/'))])
        .args(["-e", &format!("LIGHTHOUSE_CRAWL_URL={}", job.url)])
        // Passed through docker's own environment rather than its arguments, so the token isn't in `ps`.
        .args(["-e", "LIGHTHOUSE_CRAWL_TOKEN"])
        .env("LIGHTHOUSE_CRAWL_TOKEN", &token)
        .args(["-e", &format!("LIGHTHOUSE_USER_AGENT={}", job.user_agent.as_deref().unwrap_or_default())])
        .arg(&config.image)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("Failed to run docker")?;

    // Prefix the container's output with its job so concurrent crawls can be told apart in the logs.
    let job_id = job.id;
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                println!("[job {job_id}] {line}");
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                eprintln!("[job {job_id}] {line}");
            }
        });
    }

    match tokio::time::timeout(config.timeout, child.wait()).await {
        Ok(status) => {
            let status = status.context("Failed to wait for docker")?;
            if !status.success() {
                bail!("container exited with {status}");
            }
            Ok(())
        }
        Err(_) => {
            // Killing the docker client doesn't stop the container, so remove it by name.
            let _ = Command::new("docker").args(["rm", "-f", &name]).stdout(Stdio::null()).stderr(Stdio::null()).status().await;
            bail!("container ran over {}s and was removed", config.timeout.as_secs());
        }
    }
}

// The server URL as a container sees it. Inside a container, localhost is the container itself, so a server on this
// machine's localhost (local development) is reached through host.docker.internal instead. Returns whether it did
// that, in which case the container needs host.docker.internal mapped (Docker Desktop has it already; Linux doesn't).
fn container_host(host: &Url) -> (Url, bool) {
    let local = matches!(host.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let mut url = host.clone();
    if local && url.set_host(Some("host.docker.internal")).is_err() {
        return (host.clone(), false);
    }
    (url, local)
}

// Pulls the crawl image, so a restart picks up a newer one (`docker run` only pulls an image it doesn't have, and
// otherwise keeps using the local copy however old). If that fails (offline, or a local-only image), the local copy
// is used, if there is one.
async fn pull_image(image: &str) {
    println!("==> Pulling {image}...");
    match Command::new("docker").args(["pull", "-q", image]).stdout(Stdio::null()).output().await {
        Ok(output) if output.status.success() => {}
        Ok(output) => eprintln!("[warn] Couldn't pull {image}, using the local copy if there is one: {}", String::from_utf8_lossy(&output.stderr).trim()),
        Err(e) => eprintln!("[warn] Couldn't run docker pull: {e}"),
    }
}

// Force-removes this crawler's containers, e.g. left running by a previous agent that crashed.
async fn remove_containers(crawler_id: &str) {
    let filter = format!("label={CONTAINER_LABEL}={crawler_id}");
    let Ok(output) = Command::new("docker").args(["ps", "-aq", "--filter", &filter]).output().await else {
        return;
    };
    let ids: Vec<String> = String::from_utf8_lossy(&output.stdout).split_whitespace().map(str::to_string).collect();
    if ids.is_empty() {
        return;
    }
    let _ = Command::new("docker").args(["rm", "-f"]).args(&ids).stdout(Stdio::null()).status().await;
}

// Ctrl-C, or SIGTERM from systemd / `docker stop`.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("Failed to listen for SIGTERM");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localhost_servers_are_reached_through_the_docker_host() {
        let (url, local) = container_host(&Url::parse("http://localhost:4459/").unwrap());
        assert_eq!((url.as_str(), local), ("http://host.docker.internal:4459/", true));
        let (url, local) = container_host(&Url::parse("http://127.0.0.1:4459/").unwrap());
        assert_eq!((url.as_str(), local), ("http://host.docker.internal:4459/", true));
        let (url, local) = container_host(&Url::parse("https://lighthouse.example.com/").unwrap());
        assert_eq!((url.as_str(), local), ("https://lighthouse.example.com/", false));
    }
}
