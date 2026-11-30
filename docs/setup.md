# Prerequisites
- A search backend — either [Elasticsearch](https://www.elastic.co/downloads/elasticsearch) or [OpenSearch](https://opensearch.org/downloads.html). Lighthouse speaks to both via the same REST API.
- [MariaDB](https://mariadb.com) (or MySQL)
- [Rust](https://www.rust-lang.org/) and [Node.js](https://nodejs.org/) 22+

### Prerequisites via Docker

Here are some Docker commands that can quickly set up prerequisites for you. (**Please change ``MARIADB_ROOT_PASSWORD``!!**)
#### [Elasticsearch](https://hub.docker.com/_/elasticsearch)
```
docker run -d --name elasticsearch --net somenetwork -p 9200:9200 -p 9300:9300 -e "discovery.type=single-node" elasticsearch:tag
```

#### [OpenSearch](https://hub.docker.com/r/opensearchproject/opensearch)
```
docker run -d --name opensearch --net somenetwork -p 9200:9200 -p 9600:9600 -e "discovery.type=single-node" -e "OPENSEARCH_INITIAL_ADMIN_PASSWORD=YOUR_STRONG_PASSWORD" opensearchproject/opensearch:2
```

#### [Mariadb](https://hub.docker.com/_/mariadb)
```
docker run --detach --name some-mariadb --env MARIADB_ROOT_PASSWORD=my-secret-pw --env MARIADB_USER=myuser --env MARIADB_USER_PASSWORD mariadb:latest
```

# Setup

## 1. Create the database tables
```
mysql -u root -p < sql/create_tables.sql
```
Upgrading an existing database? Run the files in [`sql/migrations/`](/sql/migrations) that are newer than it instead.

## 2. Configure
Copy [`example/lighthouse-dev-config.toml`](/example/lighthouse-dev-config.toml), point `[database.mysql]` at your database, and `[elasticsearch]` (or `[opensearch]`, with the same keys) at your search backend. Sensitive information (like passwords) is **never** stored in configurations: the config names an environment variable (`password_env`) and the value goes there.

```
[database.mysql]
username = "example-user"
password_env = "mysql_password"
hostname = "127.0.0.1"
port = 3306
database = "lighthouse"
```

`[access]` decides who can use the instance: `require_signin = true` makes searching sign-in only, and `allow_signup = false` closes the signup page (create accounts with the CLI instead, below). `[smtp]` is optional; without it, password reset links are printed to the server's log.

## 3. Set environment variables
```
export mysql_password="[YOUR_MYSQL_PASSWORD]" &&
export smtp_password="[YOUR_SMTP_PASSWORD]" &&
export search_password="[YOUR_SEARCH_PASSWORD]"
```
These are the variables the config's `*_env` keys name, so use whatever names your config gives.

## 4. Run
From the repo root, start the API server and the frontend together:
```
make dev CONFIG=../path/to/your-config.toml
```
Without `CONFIG`, it uses `example/dev/lighthouse-dev-config.toml` if you've made one (that folder is gitignored), otherwise the example config. `CONFIG` paths are relative to `server/`.
The frontend is at https://localhost:5454 (with hot reload) and the API at http://localhost:4459. The server also serves the frontend's last build (`cd frontend && npm run build`) at http://localhost:4459, as it does in production. Or run the server on its own:
```
cd server && cargo run -- config=../path/to/your-config.toml
```
In Docker/Kubernetes, put the whole config in the `lighthouse_config` environment variable instead of passing `config=` (`--config <path>` works too).

## 5. Create an account
Sign up from the frontend (`/signup`), or from the command line, which works even with signups closed:
```
make create-account EMAIL=you@example.com CONFIG=../path/to/your-config.toml
```
`make reset-password EMAIL=...` sets a new password for an account and signs it out everywhere.

## 6. Add a crawler
Crawlers run on their own VPSs (Debian/Ubuntu). On the server, generate the crawler's keys; this adds its public key to your config as a `[[crawler]]` and writes the private key to `vps-1.key`:
```
lighthouse config=path/to/your-config.toml crawler keygen vps-1
```
Restart the server, copy `vps-1.key` to the VPS (then delete it from the server), and on the VPS:
```
sudo lighthouse crawler install
sudo lighthouse crawler setup --host https://lighthouse.example.com --id vps-1 --key-file vps-1.key
```
`install` installs Docker, pulls the crawler image, and installs the crawler agent as the `lighthouse-crawler` systemd service; `setup` stores the crawler's id and key, and starts the agent (`lighthouse crawler status|logs|stop|start`). Settings are in `/etc/lighthouse/crawler/.env`. To revoke a crawler, remove its `[[crawler]]` from the config and restart the server.

# How signing in works
Lighthouse has its own accounts (it used to use [Guard](https://github.com/oracularhades/guard)). Accounts sign in with an email and password (hashed with Argon2id). Signing in enrols the browser as a *device*: it generates an ed25519 keypair, sends the public key, and keeps the private key in localStorage. Every request after that carries an [RFC 9421 HTTP Message Signature](https://www.rfc-editor.org/rfc/rfc9421) made with that key, covering the method, host, path, query and a digest of the body, which the server checks against the device's public key. The server only stores public keys, so its database can't be used to sign in. Signing out deletes the device; changing a password signs out every other device, and resetting one signs out all of them.

Accounts from the Guard era have no password yet: they set one with "Forgot password?" on the sign-in page, or an admin sets one with `reset-password`.

# How crawling works
Queue the first pages with `lighthouse config=<path> crawl <url>`; after that, links on crawled pages are queued automatically. To limit crawling to particular sites, list them in the config (a domain covers its subdomains):
```
[crawl]
allowed_domains = ["example.com", "en.wikipedia.org"]
```
URLs on other sites are never queued, ones already queued are skipped (marked `blocked`) if the list changes, and pages from them can't be indexed. Without `allowed_domains`, any site can be crawled.

Pages are only crawled where the site's robots.txt allows it ([RFC 9309](https://www.rfc-editor.org/rfc/rfc9309): the group for the crawler's product token, the first word of `user_agent`, otherwise `*`). Lighthouse also honours Cloudflare's [Content Signals](https://blog.cloudflare.com/content-signals-policy/): if a site's robots.txt has a `Content-Signal` line that doesn't say `search=yes`, it isn't crawled. A robots.txt without one expresses no preference, so only its rules apply, unless `require_search_signal = true`, which only crawls sites that say `search=yes`. Links found on pages are checked before they're queued (URLs robots.txt disallows are marked `disallowed`), and so is `lighthouse crawl`. If a site's robots.txt can't be fetched (a server error or timeout), its URLs wait and are tried again later; if it has none (a 404), there are no restrictions. robots.txt is cached in OpenSearch (the `lighthouse-sites` index) for `robots_cache_hours` (default 24), so it isn't fetched for every URL.

When a site first shows up in the queue, and every `sitemap_refresh_hours` after that (default 168, a week), its sitemaps are read: the ones its robots.txt lists, otherwise `/sitemap.xml`, including sitemap indexes and gzipped sitemaps. Their pages on that site are queued, and go through the same allowlist and robots.txt checks as any other URL.

The server fetches robots.txt and sitemaps itself, using `user_agent`, and only from the public internet: URLs that name or resolve to private, loopback or link-local addresses (or redirect there) are refused, so a crawled page can't point the server at its own network.

`user_agent` in the same section sets what the crawlers' browser identifies as (default `LighthouseBot/1.0`). The server sends it to crawlers with each job, so changing it only needs a server restart.

The crawler renders arbitrary pages, so every crawl container is treated as compromised by the page it loads. The agent on each crawler VPS claims a URL from the server's queue (signing the request with the VPS's private key, keyid `crawler:<id>`), then starts a brand-new container for it with a *crawl token*: a short-lived credential signed by the VPS's key and locked to that URL's site and job. The container posts what it found to `/api/native-v1/crawler/index` with the token, and the server only accepts pages from that site with it. The container is then thrown away, and it never sees the VPS's key. Containers run on their own Docker network (`lighthouse-crawl`) with firewall rules the agent keeps in place, so they can reach the public internet and the Lighthouse server but not the VPS itself, its private network, the cloud metadata service, or each other. A page that takes over its container can only change what's indexed for its own site, which its owner could do anyway by changing the site.
