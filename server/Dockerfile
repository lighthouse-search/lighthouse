# syntax=docker/dockerfile:1
# Lighthouse: the API server, which also serves the frontend's static export. Build from the repository root:
#   docker build -f server/Dockerfile -t lighthouse .
#
# Runtime configuration (all environment variables):
#   lighthouse_config        TOML config (see example/lighthouse-dev-config.toml)
#   LIGHTHOUSE_ADDRESS       listen address, default 0.0.0.0:80
#   LIGHTHOUSE_FRONTEND_URL  this instance's public URL, for links in password reset emails
# plus whichever environment variables the config's *_env keys name (e.g. the database and search passwords).

# The server binary comes from one of two stages, picked with --build-arg SERVER_BINARY:
#   source    (default) compile it here, for local builds.
#   prebuilt  copy in server/dist/linux-<arch>/lighthouse, already compiled by CI (.github/workflows/main.yml), so
#             the binary published to releases and the one in the image are the same build, made once.
ARG SERVER_BINARY=source

# Always the latest toolchain, on Debian bookworm: the binary links glibc and the MySQL client library dynamically,
# so it's built on bookworm (glibc 2.36) to run on Debian 12+ and Ubuntu 23.04+. The runtime image below is the
# newer trixie, which runs it as is (same libmariadb.so.3 and libssl.so.3). CI builds the release binary in the
# same image.
FROM rust:bookworm AS server-source
RUN apt-get update && apt-get install -y --no-install-recommends default-libmysqlclient-dev pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY server/Cargo.toml server/Cargo.lock server/build.rs ./
COPY server/assets ./assets
COPY server/src ./src
RUN cargo build --release --locked && cp target/release/lighthouse /lighthouse

FROM scratch AS server-prebuilt
ARG TARGETARCH
# Actions artifacts don't keep the executable bit.
COPY --chmod=755 server/dist/linux-${TARGETARCH}/lighthouse /lighthouse

FROM server-${SERVER_BINARY} AS server

FROM node:latest AS build-frontend
WORKDIR /build/frontend
# Dependencies first, so they're cached until the manifests change. lighthouse-npm is a file: dependency.
COPY frontend/package.json frontend/package-lock.json ./
COPY frontend/lighthouse-npm ./lighthouse-npm
RUN npm ci
COPY frontend ./
# Static export to _static (frontend/next.config.ts).
RUN npm run build

FROM debian:trixie-slim
# libmariadb3: the MySQL client library the server links against. openssl: libssl, for SMTP over TLS.
# libcap2-bin: setcap, below.
RUN apt-get update && apt-get install -y --no-install-recommends libmariadb3 openssl ca-certificates libcap2-bin && rm -rf /var/lib/apt/lists/*
RUN useradd --system --no-create-home lighthouse
COPY --from=server /lighthouse /usr/local/bin/lighthouse
COPY --from=build-frontend /build/frontend/_static /app/frontend
# Lets the non-root user bind port 80.
RUN setcap 'cap_net_bind_service=+ep' /usr/local/bin/lighthouse
USER lighthouse
ENV LIGHTHOUSE_ADDRESS=0.0.0.0:80
ENV LIGHTHOUSE_FRONTEND_DIR=/app/frontend
EXPOSE 80
CMD ["lighthouse"]
