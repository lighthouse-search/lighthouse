#!/usr/bin/env bash
# Installs the latest Lighthouse release into /usr/local/bin.
#   wget -qO- https://raw.githubusercontent.com/lighthouse-search/lighthouse/main/scripts/install.sh | bash
# Set LIGHTHOUSE_VERSION to install a specific release tag, or INSTALL_DIR to install elsewhere.
set -euo pipefail

REPO="lighthouse-search/lighthouse"
INSTALL_DIR="${INSTALL_DIR:-/usr/local/bin}"

err() { echo "error: $*" >&2; exit 1; }

case "$(uname -s)-$(uname -m)" in
	Linux-x86_64|Linux-amd64) ASSET="lighthouse-linux-x86_64.tar.gz" ;;
	*) err "no prebuilt release for $(uname -s) $(uname -m); build from source instead" ;;
esac

if command -v curl >/dev/null; then
	fetch() { curl -fsSL "$1"; }
	download() { curl -fsSL -o "$2" "$1"; }
elif command -v wget >/dev/null; then
	fetch() { wget -qO- "$1"; }
	download() { wget -qO "$2" "$1"; }
else
	err "curl or wget is required"
fi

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
