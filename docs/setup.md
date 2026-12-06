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

## 1. Configure
Copy [`example/lighthouse-dev-config.toml`](/example/lighthouse-dev-config.toml), point `[database.mysql]` at your database, and `[elasticsearch]` (or `[opensearch]`, with the same keys) at your search backend. Sensitive information (like passwords) is **never** stored in configurations: the config names an environment variable (`password_env`) and the value goes there.

```
export mysql_password="[YOUR_MYSQL_PASSWORD]" &&
export smtp_password="[YOUR_SMTP_PASSWORD]" &&
export search_password="[YOUR_SEARCH_PASSWORD]"
```

```
[database.mysql]
username = "example-user"
password_env = "mysql_password"
hostname = "127.0.0.1"
port = 3306
database = "lighthouse"
```

## 2. Run
### Linux
Install the latest release into `/usr/local/bin`:
```
wget -qO- https://raw.githubusercontent.com/lighthouse-search/lighthouse/main/scripts/install.sh | bash
```
### Docker
```
docker pull ghcr.io/lighthouse-search/lighthouse:latest
docker run -d --name lighthouse -p 443:4459 -e "config=/config.toml" lighthouse:latest
```

### Kubernetes
```
curl https://raw.githubusercontent.com/lighthouse-search/lighthouse/main/kubernetes/standard.yml -o standard.yaml
```
Edit your Kubernetes config, when you're ready:
```
kubectl apply -f standard.yaml
```

## 3. Create an account
Sign up from the frontend (`/signup`), or from the command line, which works even with signups closed:
```
make create-account EMAIL=you@example.com CONFIG=../path/to/your-config.toml
```
`make reset-password EMAIL=...` sets a new password for an account and signs it out everywhere.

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