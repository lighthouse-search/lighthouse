#!/usr/bin/env bash
# Installs the latest Lighthouse release into /usr/local/bin.
#   wget -qO- https://raw.githubusercontent.com/lighthouse-search/lighthouse/main/scripts/install.sh | bash
# Set LIGHTHOUSE_VERSION to install a specific release tag, or INSTALL_DIR to install elsewhere.
set -euo pipefail

REPO="lighthouse-search/lighthouse"
INSTALL_DIR="${INSTALL_DIR:-/usr/local/bin}"

err() { echo "error: $*" >&2; exit 1; }

# Asks a y/n question. It reads the terminal, not stdin, because stdin is this script when it's piped into bash.
# With no terminal (CI, Docker builds) the answer is no.
confirm() {
	local answer=""
	printf '%s y/n ' "$1" 2>/dev/null >/dev/tty || return 1
	read -r answer 2>/dev/null </dev/tty || return 1
	case "$answer" in [yY]|[yY][eE][sS]) return 0 ;; *) return 1 ;; esac
}

if command -v curl >/dev/null; then
	fetch() { curl -fsSL "$1"; }
	download() { curl -fsSL -o "$2" "$1"; }
elif command -v wget >/dev/null; then
	fetch() { wget -qO- "$1"; }
	download() { wget -qO "$2" "$1"; }
else
	err "curl or wget is required"
fi

# Node.js and Rust, for building Lighthouse from source. Both install per user, so they're checked in their usual
# places too: this shell doesn't load the profile that puts them on PATH.
export NVM_DIR="${NVM_DIR:-$HOME/.nvm}"
if ! command -v node >/dev/null && ! { [ -s "$NVM_DIR/nvm.sh" ] && (set +eu; . "$NVM_DIR/nvm.sh" && command -v node >/dev/null); }; then
	if confirm "Do you want to install NodeJS?"; then
		fetch "https://raw.githubusercontent.com/nvm-sh/nvm/v0.41.0/install.sh" | bash
		# nvm doesn't work under set -eu.
		set +eu
		. "$NVM_DIR/nvm.sh"
		nvm install node
		set -eu
	fi
fi
if ! command -v cargo >/dev/null && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
	if confirm "Do you want to install Rust?"; then
		# -y: they've just said yes, so skip rustup's own prompt.
		if command -v curl >/dev/null; then
			curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
		else
			wget --https-only --secure-protocol=TLSv1_2 -qO- https://sh.rustup.rs | sh -s -- -y
		fi
	fi
fi

case "$(uname -s)-$(uname -m)" in
	Linux-x86_64|Linux-amd64) ASSET="lighthouse-linux-x86_64.tar.gz" ;;
	*) err "no prebuilt release for $(uname -s) $(uname -m); build from source instead" ;;
esac

if [ -z "${LIGHTHOUSE_VERSION:-}" ]; then
	LIGHTHOUSE_VERSION="$(fetch "https://api.github.com/repos/$REPO/releases/latest" \
		| grep -m1 '"tag_name"' | sed -E 's/.*"tag_name": *"([^"]+)".*/\1/')"
	[ -n "$LIGHTHOUSE_VERSION" ] || err "could not find the latest release"
fi
echo "Installing Lighthouse $LIGHTHOUSE_VERSION to $INSTALL_DIR"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
BASE_URL="https://github.com/$REPO/releases/download/$LIGHTHOUSE_VERSION"
download "$BASE_URL/$ASSET" "$TMP/$ASSET"
download "$BASE_URL/$ASSET.sha256" "$TMP/$ASSET.sha256"

cd "$TMP"
if command -v sha256sum >/dev/null; then
	sha256sum -c --quiet "$ASSET.sha256" || err "checksum mismatch"
else
	shasum -a 256 -c --quiet "$ASSET.sha256" || err "checksum mismatch"
fi
tar -xzf "$ASSET" lighthouse

SUDO=""
if [ ! -w "$INSTALL_DIR" ] && [ "$(id -u)" -ne 0 ]; then
	SUDO="sudo"
fi
$SUDO install -m 755 lighthouse "$INSTALL_DIR/lighthouse"
echo "Installed $INSTALL_DIR/lighthouse"
