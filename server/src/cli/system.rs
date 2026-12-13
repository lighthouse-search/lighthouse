//! Host-level helpers for the operations CLI.
//!
//! The cross-platform parts (running commands, checking for Docker) work on
//! Linux, macOS and Windows. Automatic Docker installation only makes sense on
//! Debian/Ubuntu via apt, so it's gated to Linux; everywhere else we detect
//! Docker and point the user at Docker Desktop. This is the Rust counterpart to
//! the prelude of crawling/deploy/setup.sh.

use std::io::{IsTerminal, Write};
use std::process::Command;

use anyhow::{bail, Context, Result};

/// Asks a yes/no question, where no is the default. Fails with `otherwise` if there's no terminal to ask in.
pub fn confirm(question: &str, otherwise: &str) -> Result<bool> {
    if !std::io::stdin().is_terminal() {
        bail!("{otherwise}");
    }
    print!("{question} [y/N] ");
    std::io::stdout().flush().ok();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).context("reading stdin")?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

/// Run a command with inherited stdio, erroring if it exits non-zero.
pub fn run(cmd: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(cmd)
        .args(args)
        .status()
        .with_context(|| format!("failed to spawn `{cmd}` (is it installed and on PATH?)"))?;
    if !status.success() {
        bail!("`{cmd} {}` exited with {status}", args.join(" "));
    }
    Ok(())
}

/// Run a command and capture its trimmed stdout.
fn capture(cmd: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .with_context(|| format!("failed to spawn `{cmd}`"))?;
    if !out.status.success() {
        bail!("`{cmd} {}` exited with {}", args.join(" "), out.status);
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// True if `docker` and the Compose v2 plugin are both available and the daemon
/// is reachable. Works on every platform.
pub fn docker_ready() -> bool {
    Command::new("docker")
        .args(["compose", "version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Make sure Docker is usable, installing it where we safely can.
///
/// - Debian/Ubuntu: installs Docker Engine + Compose plugin from Docker's apt
///   repo (idempotent).
/// - macOS / Windows / other Linux: we can't reliably install Docker Desktop
///   non-interactively, so we bail with instructions instead of guessing.
pub fn ensure_docker() -> Result<()> {
    if docker_ready() {
        println!("==> Docker + Compose plugin already present — skipping install.");
        return Ok(());
    }
    install_docker_for_platform()
}

/// Make sure we're root on Linux (re-exec'ing under sudo if not), for writing
/// the systemd unit and /etc/lighthouse. Nothing to do elsewhere.
pub fn require_root() -> Result<()> {
    #[cfg(target_os = "linux")]
    linux::require_root_or_reexec()?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn install_docker_for_platform() -> Result<()> {
    bail!(
        "Docker isn't installed or the daemon isn't running.\n\
         Install Docker Desktop, start it, then re-run `lighthouse crawler install`:\n  \
         https://docs.docker.com/get-docker/"
    )
}

#[cfg(target_os = "linux")]
fn install_docker_for_platform() -> Result<()> {
    linux::install_docker()
}

/// Debian/Ubuntu-specific Docker installation. Mirrors install_docker() in
/// crawling/deploy/setup.sh. Compiled only on Linux.
#[cfg(target_os = "linux")]
mod linux {
    use super::{capture, run};
    use anyhow::{bail, Context, Result};
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    extern "C" {
        // Reading the process uid is always safe; we avoid the `libc` crate for
        // a single symbol.
        #[link_name = "geteuid"]
        fn geteuid() -> u32;
    }

    fn is_root() -> bool {
        unsafe { geteuid() == 0 }
    }

    fn which(bin: &str) -> bool {
        capture("sh", &["-c", &format!("command -v {bin}")])
            .map(|s| !s.is_empty())
            .unwrap_or(false)
    }

    /// Ensure we're root, re-exec'ing the whole command under `sudo -E` if not
    /// (so the user types their password at most once). Returns only when root.
    pub fn require_root_or_reexec() -> Result<()> {
        if is_root() {
            return Ok(());
        }
        if !which("sudo") {
            bail!("this needs root — re-run as root or install sudo");
        }
        let exe = std::env::current_exe().context("could not resolve own path")?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        eprintln!("==> This needs root; re-running under sudo...");
        // exec() replaces this process and only returns on failure.
        let err = Command::new("sudo").arg("-E").arg(exe).args(args).exec();
        Err(err).context("failed to re-exec under sudo")
    }

    struct OsRelease {
        id: String,
        id_like: String,
        codename: String,
    }

    impl OsRelease {
        fn detect() -> Result<Self> {
            let text = std::fs::read_to_string("/etc/os-release")
                .context("/etc/os-release missing — can't identify the Linux distro")?;
            let get = |key: &str| -> String {
                text.lines()
                    .find_map(|l| l.strip_prefix(&format!("{key}=")))
                    .map(|v| v.trim_matches('"').to_string())
                    .unwrap_or_default()
            };
            let codename = {
                let c = get("VERSION_CODENAME");
                if c.is_empty() { get("UBUNTU_CODENAME") } else { c }
            };
            Ok(OsRelease { id: get("ID"), id_like: get("ID_LIKE"), codename })
        }

        /// Which Docker apt repo flavour to use: "debian" or "ubuntu".
        fn docker_distro(&self) -> &'static str {
            let haystack = format!(" {} {} ", self.id, self.id_like);
            if self.id != "ubuntu" && haystack.contains(" debian ") {
                "debian"
            } else {
                "ubuntu"
            }
        }

        fn assert_supported(&self) -> Result<()> {
            match self.id.as_str() {
                "ubuntu" | "debian" => Ok(()),
                other => {
                    let like = format!(" {} ", self.id_like);
                    if like.contains(" debian ") || like.contains(" ubuntu ") {
                        eprintln!("[warn] untested distro '{other}', treating it as {}", self.id_like);
                        Ok(())
                    } else {
                        bail!(
                            "automatic Docker install only supports Debian/Ubuntu (found '{other}').\n\
                             Install Docker manually, then re-run: https://docs.docker.com/engine/install/"
                        )
                    }
                }
            }
        }
    }

    pub fn install_docker() -> Result<()> {
        let os = OsRelease::detect()?;
        os.assert_supported()?;
        require_root_or_reexec()?;

        let distro = os.docker_distro();
        if os.codename.is_empty() {
            bail!("could not determine the release codename from /etc/os-release");
        }
        println!("==> Installing Docker Engine + Compose plugin ({distro}/{}).", os.codename);

        std::env::set_var("DEBIAN_FRONTEND", "noninteractive");
        run("apt-get", &["update", "-y"])?;
        run("apt-get", &["install", "-y", "ca-certificates", "curl"])?;

        std::fs::create_dir_all("/etc/apt/keyrings").context("creating /etc/apt/keyrings")?;
        let keyring = "/etc/apt/keyrings/docker.asc";
        if !Path::new(keyring).exists() {
            run("curl", &[
                "-fsSL",
                &format!("https://download.docker.com/linux/{distro}/gpg"),
                "-o",
                keyring,
            ])?;
            run("chmod", &["a+r", keyring])?;
        }

        let arch = capture("dpkg", &["--print-architecture"])?;
        let repo = format!(
            "deb [arch={arch} signed-by={keyring}] https://download.docker.com/linux/{distro} {} stable\n",
            os.codename
        );
        std::fs::write("/etc/apt/sources.list.d/docker.list", repo)
            .context("writing /etc/apt/sources.list.d/docker.list")?;

        run("apt-get", &["update", "-y"])?;
        run("apt-get", &[
            "install", "-y",
            "docker-ce", "docker-ce-cli", "containerd.io",
            "docker-buildx-plugin", "docker-compose-plugin",
        ])?;
        run("systemctl", &["enable", "--now", "docker"])?;
        println!("==> Docker installed.");
        Ok(())
    }
}
