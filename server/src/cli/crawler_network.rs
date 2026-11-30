//! Network isolation for crawl containers.
//!
//! A crawl container has to be assumed compromised by the page it loads, so
//! it must only be able to reach the public internet (to crawl) and the
//! Lighthouse server (to report back). Not the VPS itself, not its LAN or VPC,
//! not the cloud metadata service (169.254.169.254), and not other containers.
//!
//! Crawl containers run on their own bridge network, `lighthouse-crawl`
//! (bridge interface `lh-crawl0`), with inter-container traffic and IPv6 off.
//! On Linux the agent also installs iptables rules for that interface:
//!
//!   * DOCKER-USER (forwarded traffic) jumps to LIGHTHOUSE-CRAWL, which
//!     rejects private, loopback, link-local, CGNAT, multicast and reserved
//!     destinations.
//!   * INPUT (traffic to the VPS itself, at any of its addresses) jumps to
//!     LIGHTHOUSE-CRAWL-HOST, which rejects everything.
//!
//! Both allow the Lighthouse server's address and port, and DNS to the VPS's
//! resolvers, in case those are private (e.g. a VPC resolver). The chains are
//! rewritten atomically (`iptables-restore --noflush`) before every crawl, so
//! a firewall reload can't silently leave containers unfiltered, and the agent
//! refuses to start a container if the rules can't be applied.
//!
//! Elsewhere (Docker Desktop) there's no iptables to manage; containers still
//! get the dedicated network, and the agent warns that egress isn't filtered.

use std::net::Ipv4Addr;

use anyhow::{bail, Context, Result};
use tokio::process::Command;
use tokio::sync::Mutex;
use url::Url;

pub const NETWORK: &str = "lighthouse-crawl";
const BRIDGE: &str = "lh-crawl0";
const FORWARD_CHAIN: &str = "LIGHTHOUSE-CRAWL";
const HOST_CHAIN: &str = "LIGHTHOUSE-CRAWL-HOST";

// Everything that isn't the public internet (IANA special-purpose IPv4 ranges).
const BLOCKED: &[&str] = &[
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.0.0.0/24",
    "192.0.2.0/24",
    "192.88.99.0/24",
    "192.168.0.0/16",
    "198.18.0.0/15",
    "198.51.100.0/24",
    "203.0.113.0/24",
    "224.0.0.0/4",
    "240.0.0.0/4",
];

pub struct Isolation {
    // The iptables-restore input that (re)writes both chains.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    rules: String,
    // Serialises re-applying, so two crawls can't both insert the jumps.
    lock: Mutex<()>,
}

impl Isolation {
    /// Creates (or fixes) the network and works out the rules. Call once, when
    /// the agent starts and no crawl containers are running.
    pub async fn setup(host: &Url) -> Result<Isolation> {
        ensure_network(true).await?;

        let lighthouse = lighthouse_addresses(host).await?;
        let resolvers = resolvers();
        let isolation = Isolation { rules: rules(&lighthouse, &resolvers), lock: Mutex::new(()) };

        #[cfg(not(target_os = "linux"))]
        eprintln!(
            "[warn] Crawl containers can reach private networks: egress filtering needs iptables, so it's Linux-only."
        );
        isolation.ensure().await?;
        Ok(isolation)
    }

    /// Makes sure the network exists and the firewall rules are in place.
    /// Called before every crawl container starts.
    pub async fn ensure(&self) -> Result<()> {
        let _guard = self.lock.lock().await;
        ensure_network(false).await?;
        #[cfg(target_os = "linux")]
        apply_firewall(&self.rules).await.context(
            "Couldn't apply the crawl network's firewall rules, so no crawl containers will be started \
             (the agent needs root, iptables, and Docker's iptables integration)",
        )?;
        Ok(())
    }
}

// The network, created with the options isolation relies on. At startup (`fix`), a network with the wrong options
// is replaced; later it's only recreated if it's gone.
async fn ensure_network(fix: bool) -> Result<()> {
    let inspect = Command::new("docker")
        .args(["network", "inspect", NETWORK, "--format", "{{json .Options}} {{.EnableIPv6}}"])
        .output()
        .await
        .context("Failed to run docker")?;
    if inspect.status.success() {
        if !fix {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&inspect.stdout);
        let (options, ipv6) = text.trim().rsplit_once(' ').unwrap_or((text.trim(), ""));
        let options: serde_json::Value = serde_json::from_str(options).unwrap_or_default();
        if options["com.docker.network.bridge.name"] == BRIDGE
            && options["com.docker.network.bridge.enable_icc"] == "false"
            && ipv6 == "false"
        {
            return Ok(());
        }
        println!("==> Recreating the {NETWORK} network with isolation options...");
        run_docker(&["network", "rm", NETWORK]).await?;
    }

    run_docker(&[
        "network", "create",
        "--driver", "bridge",
        "--ipv6=false",
        "--opt", &format!("com.docker.network.bridge.name={BRIDGE}"),
        "--opt", "com.docker.network.bridge.enable_icc=false",
        "--label", "lighthouse.crawler",
        NETWORK,
    ]).await
}

async fn run_docker(args: &[&str]) -> Result<()> {
    let output = Command::new("docker").args(args).output().await.context("Failed to run docker")?;
    if !output.status.success() {
        bail!("`docker {}` failed: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(())
}

// The Lighthouse server's IPv4 addresses and port (the network has no IPv6, so only IPv4 is reachable).
async fn lighthouse_addresses(host: &Url) -> Result<Vec<(Ipv4Addr, u16)>> {
    let name = host.host_str().context("LIGHTHOUSE_HOST has no host")?;
    let port = host.port_or_known_default().context("LIGHTHOUSE_HOST has no port")?;
    let addresses: Vec<(Ipv4Addr, u16)> = tokio::net::lookup_host((name, port))
        .await
        .with_context(|| format!("Couldn't resolve {name}"))?
        .filter_map(|address| match address.ip() {
            std::net::IpAddr::V4(ip) => Some((ip, port)),
            std::net::IpAddr::V6(_) => None,
        })
        .collect();
    if addresses.is_empty() {
        bail!("{name} has no IPv4 address, and crawl containers only have IPv4");
    }
    Ok(addresses)
}

// The VPS's DNS resolvers. Docker's embedded DNS may forward to them from inside the container's network, and
// they're often private (a VPC resolver), so they're let through for DNS only. systemd-resolved's stub
// (127.0.0.53) isn't reachable from containers, so its upstreams are read too.
fn resolvers() -> Vec<Ipv4Addr> {
    let mut found: Vec<Ipv4Addr> = Vec::new();
    for path in ["/etc/resolv.conf", "/run/systemd/resolve/resolv.conf"] {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        for ip in parse_resolvers(&text) {
            if !found.contains(&ip) {
                found.push(ip);
            }
        }
    }
    found
}

fn parse_resolvers(text: &str) -> Vec<Ipv4Addr> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("nameserver"))
        .filter_map(|ip| ip.trim().parse::<Ipv4Addr>().ok())
        .filter(|ip| !ip.is_loopback())
        .collect()
}

// iptables-restore input for both chains. Declaring a chain with --noflush empties it, so the whole thing replaces
// the chains in one atomic commit.
fn rules(lighthouse: &[(Ipv4Addr, u16)], resolvers: &[Ipv4Addr]) -> String {
    let mut allow: Vec<String> = vec!["-m conntrack --ctstate ESTABLISHED,RELATED -j RETURN".to_string()];
    for (ip, port) in lighthouse {
        allow.push(format!("-d {ip}/32 -p tcp --dport {port} -j RETURN"));
    }
    for ip in resolvers {
        allow.push(format!("-d {ip}/32 -p udp --dport 53 -j RETURN"));
        allow.push(format!("-d {ip}/32 -p tcp --dport 53 -j RETURN"));
    }

    let mut lines = vec![
        "*filter".to_string(),
        format!(":{FORWARD_CHAIN} - [0:0]"),
        format!(":{HOST_CHAIN} - [0:0]"),
    ];
    for rule in &allow {
        lines.push(format!("-A {FORWARD_CHAIN} {rule}"));
    }
    for cidr in BLOCKED {
        lines.push(format!("-A {FORWARD_CHAIN} -d {cidr} -j REJECT"));
    }
    for rule in &allow {
        lines.push(format!("-A {HOST_CHAIN} {rule}"));
    }
    lines.push(format!("-A {HOST_CHAIN} -j REJECT"));
    lines.push("COMMIT".to_string());
    lines.join("\n") + "\n"
}

#[cfg(target_os = "linux")]
async fn apply_firewall(rules: &str) -> Result<()> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;

    let mut restore = Command::new("iptables-restore")
        .arg("--noflush")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Failed to run iptables-restore")?;
    restore.stdin.take().context("iptables-restore stdin")?.write_all(rules.as_bytes()).await?;
    let output = restore.wait_with_output().await?;
    if !output.status.success() {
        bail!("iptables-restore failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }

    // Jump to the chains first thing, for traffic from the crawl bridge. DOCKER-USER is Docker's hook for user rules
    // on forwarded container traffic; it's missing if Docker's iptables integration is off.
    for (parent, chain) in [("DOCKER-USER", FORWARD_CHAIN), ("INPUT", HOST_CHAIN)] {
        let rule = ["-i", BRIDGE, "-j", chain];
        let present = Command::new("iptables").arg("-C").arg(parent).args(rule)
            .stderr(Stdio::null())
            .status().await
            .context("Failed to run iptables")?
            .success();
        if !present {
            let output = Command::new("iptables").args(["-I", parent, "1"]).args(rule).output().await.context("Failed to run iptables")?;
            if !output.status.success() {
                bail!("`iptables -I {parent}` failed: {}", String::from_utf8_lossy(&output.stderr).trim());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_lighthouse_and_resolvers_before_blocking() {
        let rules = rules(&[("10.0.0.5".parse().unwrap(), 443)], &["169.254.169.253".parse().unwrap()]);
        let position = |needle: &str| rules.find(needle).unwrap_or_else(|| panic!("missing {needle}\n{rules}"));

        let allow_lighthouse = position("-A LIGHTHOUSE-CRAWL -d 10.0.0.5/32 -p tcp --dport 443 -j RETURN");
        let allow_dns = position("-A LIGHTHOUSE-CRAWL -d 169.254.169.253/32 -p udp --dport 53 -j RETURN");
        let block_private = position("-A LIGHTHOUSE-CRAWL -d 10.0.0.0/8 -j REJECT");
        let block_metadata = position("-A LIGHTHOUSE-CRAWL -d 169.254.0.0/16 -j REJECT");
        assert!(allow_lighthouse < block_private && allow_dns < block_metadata);

        let host_allow = position("-A LIGHTHOUSE-CRAWL-HOST -d 10.0.0.5/32 -p tcp --dport 443 -j RETURN");
        assert!(host_allow < position("-A LIGHTHOUSE-CRAWL-HOST -j REJECT"));
        assert!(rules.starts_with("*filter\n:LIGHTHOUSE-CRAWL - [0:0]\n:LIGHTHOUSE-CRAWL-HOST - [0:0]\n"));
        assert!(rules.ends_with("COMMIT\n"));
    }

    #[test]
    fn parses_resolvers() {
        let text = "# generated\nnameserver 127.0.0.53\nnameserver 10.0.0.2\nnameserver  1.1.1.1\nnameserver fe80::1\nsearch example\n";
        assert_eq!(parse_resolvers(text), vec!["10.0.0.2".parse::<Ipv4Addr>().unwrap(), "1.1.1.1".parse().unwrap()]);
    }
}
