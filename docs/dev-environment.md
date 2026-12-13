# Prerequisites
- A search backend — either [Elasticsearch](https://www.elastic.co/downloads/elasticsearch) or [OpenSearch](https://opensearch.org/downloads.html). Lighthouse speaks to both via the same REST API.
- [MariaDB](https://mariadb.com) 10.6+ (or MySQL 8.0.1+), for `SKIP LOCKED`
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