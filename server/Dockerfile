# Lighthouse: the API server, which also serves the frontend's static export. Build from the repository root:
#   docker build -f server/Dockerfile -t lighthouse .
#
# Runtime configuration (all environment variables):
#   lighthouse_config        TOML config (see example/lighthouse-dev-config.toml)
#   LIGHTHOUSE_ADDRESS       listen address, default 0.0.0.0:80
#   LIGHTHOUSE_FRONTEND_URL  this instance's public URL, for links in password reset emails
#   search_backend, search_host, search_username, search_password (see docs/setup.md)
# plus whichever environment variables the config's *_env keys name (e.g. the database password).

# Always the latest toolchains. rust:latest is built on the current Debian stable, so the runtime image below is
# debian:stable-slim: the binary needs the same glibc and MySQL client library it was linked against.
FROM rust:latest AS build-server
RUN apt-get update && apt-get install -y --no-install-recommends default-libmysqlclient-dev pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY server/Cargo.toml server/Cargo.lock ./
COPY server/assets ./assets
COPY server/src ./src
RUN cargo build --release --locked

FROM node:latest AS build-frontend
WORKDIR /build/frontend
# Dependencies first, so they're cached until the manifests change. lighthouse-npm is a file: dependency.
COPY frontend/package.json frontend/package-lock.json ./
COPY frontend/lighthouse-npm ./lighthouse-npm
RUN npm ci
COPY frontend ./
# Static export to _static (frontend/next.config.ts).
RUN npm run build

FROM debian:stable-slim
# libmariadb3: the MySQL client library the server links against. openssl: libssl, for SMTP over TLS.
# libcap2-bin: setcap, below.
RUN apt-get update && apt-get install -y --no-install-recommends libmariadb3 openssl ca-certificates libcap2-bin && rm -rf /var/lib/apt/lists/*
RUN useradd --system --no-create-home lighthouse
COPY --from=build-server /build/target/release/lighthouse /usr/local/bin/lighthouse
COPY --from=build-frontend /build/frontend/_static /app/frontend
# Lets the non-root user bind port 80.
RUN setcap 'cap_net_bind_service=+ep' /usr/local/bin/lighthouse
USER lighthouse
ENV LIGHTHOUSE_ADDRESS=0.0.0.0:80
ENV LIGHTHOUSE_FRONTEND_DIR=/app/frontend
EXPOSE 80
CMD ["lighthouse"]
