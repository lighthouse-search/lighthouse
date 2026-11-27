#!/usr/bin/env bash
#
# Set up the Lighthouse crawler on a fresh Debian/Ubuntu VPS.
#
# What it does:
#   1. Installs Docker Engine + the Compose v2 plugin from Docker's official
#      apt repository (idempotent — skips if already present).
#   2. Creates .env from .env.example and makes sure LIGHTHOUSE_HOST is set.
#   3. Builds the crawler image and starts the crawl loops via Compose.
#
# Run it from anywhere — it locates the repo relative to this script:
#   sudo ./crawling/deploy/setup.sh
#
# Override config without prompts via environment:
#   sudo LIGHTHOUSE_HOST=https://lighthouse.example.com CRAWLER_REPLICAS=5 \
#     ./crawling/deploy/setup.sh
#
set -euo pipefail

# --- Locate ourselves -------------------------------------------------------
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

log()  { printf '\033[36m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[33m[warn]\033[0m %s\n' "$*" >&2; }
die()  { printf '\033[31m[error]\033[0m %s\n' "$*" >&2; exit 1; }

# --- Sudo handling ----------------------------------------------------------
# Most steps need root. Re-exec under sudo if we're not root and it's around.
if [ "$(id -u)" -ne 0 ]; then
  if command -v sudo >/dev/null 2>&1; then
    log "Re-running with sudo..."
    exec sudo -E bash "$0" "$@"
  fi
  die "This script needs root. Run it as root or install sudo."
fi

# --- OS check ---------------------------------------------------------------
[ -r /etc/os-release ] || die "/etc/os-release missing — can't identify the OS."
# shellcheck disable=SC1091
. /etc/os-release
case "${ID:-}" in
  ubuntu|debian) ;;
  *)
    case " ${ID_LIKE:-} " in
      *" debian "*|*" ubuntu "*) warn "Untested derivative '${ID}', treating it as ${ID_LIKE}." ;;
      *) die "Unsupported OS '${ID:-unknown}'. This script targets Debian/Ubuntu." ;;
    esac
    ;;
esac

# Pick the Docker repo flavour + codename.
DOCKER_DISTRO="ubuntu"; case " ${ID} ${ID_LIKE:-} " in *" debian "*) [ "${ID}" != ubuntu ] && DOCKER_DISTRO="debian";; esac
CODENAME="${VERSION_CODENAME:-${UBUNTU_CODENAME:-}}"
[ -n "$CODENAME" ] || die "Could not determine the release codename from /etc/os-release."

# --- Install Docker ---------------------------------------------------------
install_docker() {
  if command -v docker >/dev/null 2>&1 && docker compose version >/dev/null 2>&1; then
    log "Docker + Compose plugin already installed — skipping install."
    return
  fi

  log "Installing Docker Engine + Compose plugin (${DOCKER_DISTRO}/${CODENAME})..."
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -y
  apt-get install -y ca-certificates curl

  install -m 0755 -d /etc/apt/keyrings
  if [ ! -f /etc/apt/keyrings/docker.asc ]; then
    curl -fsSL "https://download.docker.com/linux/${DOCKER_DISTRO}/gpg" \
      -o /etc/apt/keyrings/docker.asc
    chmod a+r /etc/apt/keyrings/docker.asc
  fi

  local arch; arch="$(dpkg --print-architecture)"
  printf 'deb [arch=%s signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/%s %s stable\n' \
    "$arch" "$DOCKER_DISTRO" "$CODENAME" > /etc/apt/sources.list.d/docker.list

  apt-get update -y
  apt-get install -y \
    docker-ce docker-ce-cli containerd.io \
    docker-buildx-plugin docker-compose-plugin

  systemctl enable --now docker
  log "Docker installed: $(docker --version)"
}
install_docker

# --- Configure .env ---------------------------------------------------------
if [ ! -f .env ]; then
  log "Creating .env from .env.example"
  cp .env.example .env
fi

# Pull current value (strip surrounding quotes if any).
current_host="$(grep -E '^LIGHTHOUSE_HOST=' .env | cut -d= -f2- | tr -d '"'"'"'' || true)"
LIGHTHOUSE_HOST="${LIGHTHOUSE_HOST:-$current_host}"

if [ -z "${LIGHTHOUSE_HOST}" ]; then
  if [ -t 0 ]; then
    read -rp "Lighthouse server URL (e.g. https://lighthouse.example.com): " LIGHTHOUSE_HOST
  fi
  [ -n "${LIGHTHOUSE_HOST}" ] || die "LIGHTHOUSE_HOST is required (set it in .env or pass it via env)."
fi
# Normalise: drop any trailing slash.
LIGHTHOUSE_HOST="${LIGHTHOUSE_HOST%/}"

# Write back the (possibly updated) values into .env.
write_env() { # key value
  local key="$1" val="$2"
  if grep -qE "^${key}=" .env; then
    # In-place replace; use | as sed delimiter since URLs contain /.
    sed -i "s|^${key}=.*|${key}=${val}|" .env
  else
    printf '%s=%s\n' "$key" "$val" >> .env
  fi
}
write_env LIGHTHOUSE_HOST "$LIGHTHOUSE_HOST"
[ -n "${CRAWLER_REPLICAS:-}" ] && write_env CRAWLER_REPLICAS "$CRAWLER_REPLICAS"
[ -n "${CRAWLER_INTERVAL:-}" ] && write_env CRAWLER_INTERVAL "$CRAWLER_INTERVAL"

log "Configured LIGHTHOUSE_HOST=${LIGHTHOUSE_HOST}"

# --- Build + launch ---------------------------------------------------------
log "Building the crawler image (this is slow the first time)..."
docker compose --env-file .env build

log "Starting crawler..."
docker compose --env-file .env up -d --remove-orphans

echo
log "Done. The crawler is running."
cat <<EOF

  Status:   docker compose -f $SCRIPT_DIR/docker-compose.yml --env-file $SCRIPT_DIR/.env ps
  Logs:     docker compose -f $SCRIPT_DIR/docker-compose.yml --env-file $SCRIPT_DIR/.env logs -f
  Stop:     docker compose -f $SCRIPT_DIR/docker-compose.yml --env-file $SCRIPT_DIR/.env down
  Rescale:  edit CRAWLER_REPLICAS in $SCRIPT_DIR/.env, then re-run this script

EOF
