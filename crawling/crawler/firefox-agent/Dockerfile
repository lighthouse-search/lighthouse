# Headless Firefox crawler — runs in an isolated, ephemeral pod.
# See kubernetes/30-lighthouse.yaml (namespace: crawler-isolated) for the
# isolation policy this image is designed to live inside: read-only root FS,
# non-root user, all capabilities dropped, no service-account token, strict
# NetworkPolicy egress.
#
# Build context: the REPO ROOT so the COPY paths can reach crawling/...
#   docker build -f crawling/crawler/firefox-agent/Dockerfile \
#     -t ghcr.io/lighthouse-search/lighthouse-crawler:latest .

# --- geckodriver fetcher (build-only; not in final image) -------------------
# Runs natively on the BUILD host (fast, no emulation) but downloads the
# geckodriver build matching the TARGET architecture, so the binary copied into
# the runtime stage is correct for both amd64 and arm64. TARGETARCH/BUILDPLATFORM
# are provided automatically by BuildKit; pick the architecture with
# `docker build --platform linux/arm64` (or linux/amd64), not by overriding
# TARGETARCH, so the runtime stage below is built for the same one.
#
# Optional build args:
#   GECKODRIVER_VERSION  a release tag (e.g. v0.37.1), or `latest` (default),
#                        which is resolved from GitHub at build time. A cached
#                        build keeps the version it resolved; rebuild with
#                        --no-cache-filter gecko to pick up a newer release.
#   GECKODRIVER_ARCH     the release asset's architecture (linux64,
#                        linux-aarch64, ...), if it shouldn't follow TARGETARCH.
FROM --platform=$BUILDPLATFORM debian:trixie-slim AS gecko
ARG TARGETARCH
ARG GECKODRIVER_VERSION=latest
ARG GECKODRIVER_ARCH=
RUN set -eux; \
    gecko_arch="$GECKODRIVER_ARCH"; \
    if [ -z "$gecko_arch" ]; then \
      case "$TARGETARCH" in \
        amd64) gecko_arch=linux64 ;; \
        arm64) gecko_arch=linux-aarch64 ;; \
        *) echo "unsupported TARGETARCH: ${TARGETARCH} (set GECKODRIVER_ARCH)" >&2; exit 1 ;; \
      esac; \
    fi; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl; \
    version="$GECKODRIVER_VERSION"; \
    if [ "$version" = latest ]; then \
      # releases/latest redirects to releases/tag/<tag>; no API token or rate limit.
      version="$(basename "$(curl -fsSL -o /dev/null -w '%{url_effective}' https://github.com/mozilla/geckodriver/releases/latest)")"; \
    fi; \
    echo "geckodriver ${version} (${gecko_arch})"; \
    curl -fsSL -o /tmp/gecko.tar.gz \
      "https://github.com/mozilla/geckodriver/releases/download/${version}/geckodriver-${version}-${gecko_arch}.tar.gz"; \
    tar -xzf /tmp/gecko.tar.gz -C /usr/local/bin; \
    chmod +x /usr/local/bin/geckodriver

# --- runtime ----------------------------------------------------------------
# No platform pin: BuildKit builds this stage once per requested target
# platform. firefox-esr ships for both amd64 and arm64 in Debian.
FROM python:3.15-slim AS runtime

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    MOZ_HEADLESS=1 \
    HOME=/home/crawler

# Only what's needed at runtime — no compilers, no wget/curl, no shells beyond
# /bin/sh. Smaller attack surface for the unsandboxed pages we'll be loading.
RUN apt-get update && \
    apt-get install -y --no-install-recommends \
      firefox-esr \
      ca-certificates \
      tini \
      libgtk-3-0 \
      libdbus-glib-1-2 \
      libasound2t64 && \
    apt-get clean && \
    rm -rf /var/lib/apt/lists/*

COPY --from=gecko /usr/local/bin/geckodriver /usr/local/bin/geckodriver

# Non-root user — UID matches runAsUser in the k8s manifest.
RUN groupadd -r -g 10001 crawler && \
    useradd  -r -u 10001 -g crawler -m -d /home/crawler -s /sbin/nologin crawler

WORKDIR /app

COPY crawling/crawler/firefox-agent/requirements.txt /app/requirements.txt
RUN pip install --no-cache-dir -r /app/requirements.txt

COPY crawling/crawler/firefox-agent/index.py       /app/index.py
COPY crawling/crawler/firefox-agent/entrypoint.sh  /app/entrypoint.sh
COPY crawling/crawler/extension                    /app/extension-src

RUN chmod +x /app/entrypoint.sh && \
    chown -R crawler:crawler /app

USER crawler
ENTRYPOINT ["/usr/bin/tini", "--", "/app/entrypoint.sh"]
