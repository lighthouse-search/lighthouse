# Prerequisites
- [OpenSearch](https://opensearch.org/downloads.html) (recommended)
or [Elasticsearch](https://www.elastic.co/downloads/elasticsearch).
- [MySQL](https://www.mysql.com)
- [Rust](https://www.rust-lang.org/) and [Node.js](https://nodejs.org/)

### Prerequisites via Docker

Here are some Docker commands that can quickly set up prerequisites for you.

#### [OpenSearch](https://hub.docker.com/r/opensearchproject/opensearch) (recommended)
```
docker run -d --name opensearch --net somenetwork -p 9200:9200 -p 9600:9600 -e "discovery.type=single-node" -e "OPENSEARCH_INITIAL_ADMIN_PASSWORD=YOUR_STRONG_PASSWORD" opensearchproject/opensearch:2
```

#### [Elasticsearch](https://hub.docker.com/_/elasticsearch)
```
docker run -d --name elasticsearch --net somenetwork -p 9200:9200 -p 9300:9300 -e "discovery.type=single-node" elasticsearch:tag
```

**Please change ``MYSQL_ROOT_PASSWORD``!!** :)
#### [MySQL](https://hub.docker.com/_/mysql)
```
docker run --detach --name some-mysql --env MYSQL_ROOT_PASSWORD=my-secret-pw --env MYSQL_USER=myuser --env MYSQL_PASSWORD=my-user-pw --env MYSQL_DATABASE=lighthouse mysql:latest
```

# Setup

## 1. Configure
Edit this config and save it as lighthouse.toml
```
export mysql_password="[YOUR_MYSQL_PASSWORD]" &&
export smtp_password="[YOUR_SMTP_PASSWORD]" &&
export opensearch_password="[YOUR_OPENSEARCH_PASSWORD]"
```

```
[features]
reverse_proxy_authentication = true

[metadata]
hostname = ["YOUR_LIGHTHOUSE_HOSTNAME"]

[database.mysql]
username = "YOUR_MYSQL_USERNAME"
password_env = "mysql_password"
hostname = "YOUR_MYSQL_HOST"
port = 3306
database = "lighthouse"

[opensearch]
host = "https://YOUR_OPENSEARCH_HOSTNAME:YOUR_OPENSEARCH_PORT"
username = "doadmin"
password_env = "opensearch_password"   # the environment variable holding the password
# ca_cert_path = "./certificates/opensearch.crt" # optional: validate the certificate against a private CA instead of the system's

# Optional: a message shown under the search box on the home page. Lines starting "- " become bullet points.
# Use triple quotes ("""...""") for several lines.
# [motd]
# content = "This instance is a demo: only some websites are indexed."

# Optional: the photo behind the home page, the topbar and the sign-in pages, and who to credit for it ("Photo by
# <credit_name>" on the home page, linking to credit_link). Without an image, it's a default photo of a seal, with its
# credit. With one, the credit is only what's set here. image = "" means no photo, just a plain dark background.
# [image]
# image = "https://images.unsplash.com/photo-..."
# credit_link = "https://unsplash.com/photos/..."
# credit_name = "The photographer"

# Who can use the instance and join it.
[access]
require_signin = false   # true: searching only for signed-in accounts
allow_signup = true      # false: no signups from the site (make accounts with: lighthouse create-account <email>)

[crawl]
allowed_domains = ["example.com", "en.wikipedia.org", "idunno.org"] # Omit this to index all domains.
user_agent = "LighthouseBot/1.0 (+YOU@YOURDOMAIN.com)"   # your own email or URL: Lighthouse won't start with this placeholder
robots_cache_hours = 24
sitemap_refresh_hours = 168

[sql.tables]
user = "user"
device = "device"
magiclink = "magiclink"
folder = "folder"
item = "item"
item_content = "item_content"
keyword = "keyword"
keyword_metadata = "keyword_metadata"
```

### A limited OpenSearch user (recommended)
The server only needs to read and write documents in the `lighthouse-*` indices, so it doesn't have to run as `doadmin`. Give it a user with read and write access to them alone (on DigitalOcean, `readwrite` on `lighthouse-*`, a wildcard pattern rather than a regex: see [note/opensearch/create-user-digitalocean.sh](../note/opensearch/create-user-digitalocean.sh)) and put that user in `[opensearch]`.

That user can't create indices, so create Lighthouse's own ones (the profile cache, per-site crawl state and imported profiles) once as the admin, with their mappings:
```
lighthouse config=lighthouse.toml indices create --username doadmin
```
Until they're there, the server logs `the lighthouse-... index is missing` and skips saving to them: searches still work, but Wikipedia profiles aren't cached and robots.txt files are fetched again.

## 2. Run
### Linux
Install the latest release into `/usr/local/bin`:
```
wget -qO- https://raw.githubusercontent.com/lighthouse-search/lighthouse/main/scripts/install.sh | bash
```
### Docker
```
docker pull ghcr.io/lighthouse-search/lighthouse:latest
docker run -d --name lighthouse -p 443:4459 \
  -e lighthouse_config="$(cat lighthouse.toml)" \
  -e mysql_password -e smtp_password -e search_password \
  ghcr.io/lighthouse-search/lighthouse:latest
```

### Kubernetes
```
curl https://raw.githubusercontent.com/lighthouse-search/lighthouse/main/kubernetes/standard.yml -o standard.yaml
```
Please edit your ``standard.yaml`` Kubernetes config. When you're ready to deploy:
```
kubectl apply -f standard.yaml
```

## 3. Create an account
Sign up from the frontend (`/signup`), or from the command line, which works even with signups closed:
```
make create-account EMAIL=you@example.com CONFIG=../path/to/your-config.toml
```
`make reset-password EMAIL=...` sets a new password for an account and signs it out everywhere.

The admin APIs (`/api/native-v1/admin/*` and `account/list`) only work for admin accounts. Make yours one:
```
cd server && cargo run -- config=../path/to/your-config.toml set-admin you@example.com
```
(or pass `--admin` to `create-account`). Upgrading an existing database? Run [`sql/migrations/2026-12-06-account-admin.sql`](/sql/migrations/2026-12-06-account-admin.sql) first.

## 4. Add a crawler
### Linux
It's recommended to run crawlers on an isolated system where you know what you're doing. Crawlers will execute webpages inside headless Firefox. While security precautions are taken...it is the internet.

#### On your Lighthouse host:
```
lighthouse config=path/to/your-config.toml crawler keygen vps-1
```

#### On your crawler host:
Run [Setup](#setup) on the machine you wish to make the crawler. Docker is required.
Restart the server, copy `vps-1.key` to the VPS (then delete it from the server), and on the VPS:
```
sudo lighthouse crawler install
sudo lighthouse crawler setup --host https://lighthouse.example.com --id vps-1 --key-file vps-1.key
```
`install` installs Docker, pulls the crawler image, and installs the crawler agent as the `lighthouse-crawler` systemd service; `setup` stores the crawler's id and key, and starts the agent (`lighthouse crawler status|logs|stop|start`). Settings are in `/etc/lighthouse/crawler/.env`. To revoke a crawler, remove its `[[crawler]]` from the config and restart the server.

##### Start the crawler
```
lighthouse crawler run
```