# Lighthouse CLI

Lighthouse ships as one binary, `lighthouse`. With no subcommand (or `serve`) it runs the API server; the other subcommands do a job and exit.

```
lighthouse [config=<path>] [<command>]
```

In development, run it through Cargo from `server/`: `cargo run -- config=../example/lighthouse-dev-config.toml <command>`.

## Install

CI publishes the binary to GitHub releases (Linux x86_64). Releases are immutable, so every build gets its own: `main-<run>.<attempt>` for each push to `main` (the newest is marked "Latest"), `nightly-<run>.<attempt>` prereleases for the `nightly` branch, and a release per `v*` tag. Without a tag, `gh release download` fetches the "Latest" one. The repository is private, so download with an authenticated `gh`:

```
sudo apt-get install -y libmariadb3 ca-certificates
gh release download --repo lighthouse-search/lighthouse --pattern 'lighthouse-linux-x86_64.tar.gz*'
sha256sum -c lighthouse-linux-x86_64.tar.gz.sha256
sudo tar -xzf lighthouse-linux-x86_64.tar.gz -C /usr/local/bin lighthouse
```

It needs glibc 2.36+ (Debian 12+, Ubuntu 23.04+), the MariaDB/MySQL client library (`libmariadb3`) and OpenSSL 3, even for the crawler commands, because it's one binary. The server image (`ghcr.io/lighthouse-search/lighthouse`) contains the same build.

## Config

Commands that need the server's config (`serve`, `create-account`, `reset-password`, `set-admin`, `profiles`, `crawler keygen`) read it from:

- `config=<path>`, `--config <path>` or `--config=<path>`, or
- the whole TOML in the `lighthouse_config` environment variable (Docker/Kubernetes).

The `crawler` commands that run on a crawler VPS don't use the server config. They keep their own settings in the crawler directory (see [Crawler VPS files](#crawler-vps-files)).

## Commands

| Command | Runs on | What it does |
| --- | --- | --- |
| `serve` | server | Runs the API server (the default). |
| `create-account <email>` | server | Creates an account. |
| `reset-password <email>` | server | Sets a new password and signs the account out everywhere. |
| `set-admin <email>` | server | Makes an account an admin (`--remove` takes it away). |
| `crawl <url>...` | server | Adds URLs to the crawl queue (`--depth` limits how many links deep it goes). |
| `crawl list` | server | Shows what's in the crawl queue. |
| `crawl remove <url>...` / `--site` / `--status` / `--all` | server | Removes URLs from the crawl queue. |
| `pages list` | server | Shows the crawled pages in the search index. |
| `pages remove <url>...` / `--prefix` / `--site` | server | Removes pages from the search index. |
| `profiles import <dump>` | server | Imports profiles from a Wikidata dump. |
| `profiles clear <search>...` / `--all` | server | Clears cached Wikipedia profiles. |
| `crawler keygen <id>` | server | Generates a crawler's keypair and adds its public key to the config. |
| `crawler install` | crawler VPS | Installs Docker, pulls the crawl image, and installs the agent service. |
| `crawler setup` | crawler VPS | Stores the server URL, crawler id and key, and starts the agent. |
| `crawler run` | crawler VPS | Runs the crawler agent in the foreground. |
| `crawler start` / `stop` / `status` / `logs` | crawler VPS | Manages the agent's systemd service. |

### `serve`

```
lighthouse config=lighthouse.toml
```

Listens on `LIGHTHOUSE_ADDRESS` (default `0.0.0.0:4459`; `lighthouse_port` is still honoured). It serves the frontend's static build from `LIGHTHOUSE_FRONTEND_DIR`, or from `frontend/` next to the binary in release builds.

### `create-account <email>`

```
lighthouse config=lighthouse.toml create-account someone@example.com [--name "Someone"] [--generate] [--admin]
```

Works even when signups are closed (`[access] allow_signup = false`). It prompts twice for the password without showing it. `--generate` creates a random password instead and prints it.

Make target: `make create-account EMAIL=someone@example.com CONFIG=...`

### `reset-password <email>`

```
lighthouse config=lighthouse.toml reset-password someone@example.com [--generate]
```

Sets a new password, prompted for or generated with `--generate`. It also signs the account out on every device.

Make target: `make reset-password EMAIL=someone@example.com CONFIG=...`

### `set-admin <email>`

```
lighthouse config=lighthouse.toml set-admin someone@example.com [--remove]
```

Makes the account an admin, so it can use the admin APIs (`/api/native-v1/admin/*` and `account/list`). `--remove` takes admin away. Either way it applies to the account's next request; it doesn't need to sign in again.

### `crawl <url>...`

```
lighthouse config=lighthouse.toml crawl https://en.wikipedia.org/wiki/Lighthouse [more urls...] [--depth <n>]
```

Adds URLs to the crawl queue as `pending`, so the next free crawler picks them up. A URL that's been crawled before is queued again; one that's already waiting or being crawled is left in place, but gets the depth given (or no limit, without `--depth`). Each URL has to be http(s) without credentials, on a site in `[crawl] allowed_domains` if the config has one, and allowed by its site's robots.txt (including a `Content-Signal` with `search=yes`, if it has one). It checks every URL before queuing any (the server checks robots.txt again when it hands a URL to a crawler, as it does for every queued URL). Each URL's site gets a sitemap job, unless it already has one: whichever Lighthouse server gets to it first reads its sitemaps, if they haven't been read within `[crawl] sitemap_refresh_hours`, and queues their pages.

`--depth <n>` limits how many links deep the crawl goes from these pages: `--depth 0` crawls just them, `--depth 1` them and the pages they link to, and so on. Each link found is queued with one less than the page it was on. Sitemaps aren't read for a depth-limited crawl, because they'd queue the whole site. Pages that are already in the queue (crawled or not) aren't queued again, so a depth-limited crawl doesn't re-crawl them. Without `--depth`, there's no limit.

### `crawl list`

```
lighthouse config=lighthouse.toml crawl list [--site en.wikipedia.org] [--status pending] [--limit 50]
```

Prints how many queued URLs there are with each status, then the newest ones (50 by default; `--limit 0` shows them all) with their id, status and depth (`-` for no limit). `--site` takes a host (it doesn't include subdomains) or a URL on it, and matches it with any scheme or port. `--status` is one of `pending`, `crawling`, `crawled`, `blocked` (outside `allowed_domains`), `disallowed` (by robots.txt) or `failed`, or `considering` for URLs queued before robots.txt was checked at hand-off (they're handed out like `pending` ones). `--site` and `--status` can be used together.

### `crawl remove`

```
lighthouse config=lighthouse.toml crawl remove https://example.com/page [more urls...]
lighthouse config=lighthouse.toml crawl remove [--site example.com] [--status failed] [--yes]
lighthouse config=lighthouse.toml crawl remove --all [--yes]
```

Deletes URLs from the crawl queue: the URLs given, every URL matching `--site` and/or `--status` (like `crawl list`), or everything with `--all`. Before removing by `--site`, `--status` or `--all`, it says how many URLs that is and asks first. `--yes` skips the question, and is needed when it isn't run in a terminal.

- A page that's being crawled when it's removed is still indexed, but its links aren't queued.
- It doesn't remove pages from the search index, only from the queue.
- A removed URL can come back if a crawled page links to it or its site's sitemap lists it, the same way it was queued in the first place.

### `pages list`

```
lighthouse config=lighthouse.toml pages list [--prefix https://en.wikipedia.org/w/] [--site en.wikipedia.org] [--limit 50]
```

Prints how many crawled pages are in the search index (`lighthouse-index`), then the URLs of the most recently indexed ones (50 by default, up to 10,000). `--prefix` matches URLs that start with it, exactly as written: case matters, and URLs longer than 256 characters can't be matched this way. `--site` takes a host (it doesn't include subdomains) or a URL on it. They can be used together.

### `pages remove`

```
lighthouse config=lighthouse.toml pages remove https://en.wikipedia.org/w/index.php?title=Special [more urls...]
lighthouse config=lighthouse.toml pages remove [--prefix https://en.wikipedia.org/w/] [--site en.wikipedia.org] [--yes]
```

Deletes pages from the search index, so they stop showing up in results straight away: the URLs given, or every page matching `--prefix` and/or `--site` (like `pages list`). Before removing by `--prefix` or `--site`, it shows how many pages that is and some of them, and asks first. `--yes` skips the question, and is needed when it isn't run in a terminal.

It leaves the crawl queue alone. That's what keeps a removed page out: a page that's in the queue as `crawled` isn't queued again when other pages link to it, so it's only crawled (and indexed) again if you `crawl` it yourself. If you also `crawl remove` it, a link to it can queue it again.

### `indices create`

```
lighthouse config=lighthouse.toml indices create --username doadmin
```

Creates Lighthouse's own indices in the search backend, with their mappings: `lighthouse-profiles` (cached Wikipedia profiles), `lighthouse-sites` (per-site crawl state) and `lighthouse-profiles-imported` (`profiles import`). Ones that are already there are left alone. `--username` creates them as another user than the config's, prompting for its password, so the server's own user only needs to read and write documents (e.g. `readwrite` on `lighthouse-*`). Servers whose user may create indices make them on first use, so there it's optional.

### `profiles import <dump>`

```
lighthouse config=lighthouse.toml profiles import latest-all.json.gz
bzcat latest-all.json.bz2 | lighthouse config=lighthouse.toml profiles import -
```

Imports a profile for every person and group (band, sports team, ...) on at least one Wikimedia project from a Wikidata JSON dump ([dumps.wikimedia.org/wikidatawiki/entities](https://dumps.wikimedia.org/wikidatawiki/entities/), `latest-all.json.gz`, refreshed weekly) into the search backend's `lighthouse-profiles-imported` index. Searches are matched against every name Wikidata has for them, including pseudonyms that Wikidata's own search doesn't look at ("rosie" finds Rosé). When several people share a name, the one with Wikipedia articles in the most languages wins.

Servers only use the import with `import = true` under `[profiles]`. They fill in each imported profile's first sentences and image from Wikipedia the first time it's shown (people without an English article of their own have neither), rebuild it from the APIs once it's older than `cache_hours`, and still look up searches the import doesn't cover on Wikipedia.

The dump is over 100 GB; it's read as it's unzipped, so it isn't unpacked to disk, but expect it to take hours. The items' facts name places and occupations, whose labels aren't in each item, so it also asks the Wikidata API for those (once per label). Importing again replaces the index's contents, and items no longer in the dump are deleted at the end.

### `profiles clear <search>...` / `profiles clear --all`

```
lighthouse config=lighthouse.toml profiles clear "kendrick lamar" [more searches...]
lighthouse config=lighthouse.toml profiles clear --all
```

Deletes cached Wikipedia profiles (the panel beside search results) from the search backend's `lighthouse-profiles` index, so the next search for them asks Wikipedia again. Searches are matched the way the server matches them, ignoring case and punctuation, so `"Kendrick Lamar!"` clears `kendrick lamar`. Searches that found no article are cached too, and cleared the same way. Imported profiles with that name (or every one, with `--all`) aren't deleted but marked expired, so they're rebuilt from the APIs when next shown. It takes effect immediately: servers don't keep profiles in memory.

## Crawler commands

Each crawler is a VPS. A Rust agent on the VPS claims URLs from the server's queue and starts a fresh, locked-down Docker container for each one. The container gets a short-lived crawl token signed by the VPS's private key, and that token only allows indexing pages on the URL's own site. See "How crawling works" in [docs/setup.md](../../../docs/setup.md).

### `crawler keygen <id>` (on the server)

```
lighthouse config=lighthouse.toml crawler keygen vps-1 [--out vps-1.key]
```

- Generates an ed25519 keypair for the crawler `vps-1`. Ids may contain `A-Z a-z 0-9 - _ .`, up to 64 characters.
- Writes the private key to `--out` (default `./<id>.key`), readable only by you. It never overwrites an existing file.
- Appends the public key to the config file:

  ```toml
  [[crawler]]
  id = "vps-1"
  public_key = "…"
  ```

  It refuses if that id is already in the config. Without `config=<path>` (for example, when the config comes from `lighthouse_config`), it prints the entry for you to add yourself.

Restart the server to pick up the new crawler. Copy the key file to the VPS, then delete it from the server. To revoke a crawler, remove its `[[crawler]]` entry and restart the server.

A new crawler VPS takes two commands, in either order. Whichever runs second starts the agent:

```
sudo lighthouse crawler install
sudo lighthouse crawler setup --host https://lighthouse.example.com --id vps-1 --key-file vps-1.key
```

### `crawler install` (on the crawler VPS)

```
sudo lighthouse crawler install
```

Sets up the host:

1. Installs Docker Engine and the Compose plugin on Debian/Ubuntu. On other systems, install Docker yourself first.
2. Re-runs itself under `sudo` if it isn't already root.
3. Takes down the old Docker Compose crawler, if an earlier version installed one.
4. Pulls the crawler image (`CRAWLER_IMAGE` from `.env`, or the default).
5. Installs and enables the `lighthouse-crawler` systemd service, then starts it if `setup` has already been run.

It's safe to run again, for example to pick up a new `lighthouse` binary in the service. The service is Linux-only. On other systems `install` stops after pulling the image, and you start the agent with `crawler run`.

### `crawler setup` (on the crawler VPS)

```
sudo lighthouse crawler setup --host https://lighthouse.example.com --id vps-1 --key-file vps-1.key
```

| Flag | Env | Default |
| --- | --- | --- |
| `--host` | `LIGHTHOUSE_HOST` | required (prompted for if interactive); `https://` if no scheme is given |
| `--id` | `CRAWLER_ID` | required (prompted for if interactive) |
| `--key-file` | `LIGHTHOUSE_CRAWLER_KEY` (the key itself) | the key already installed, otherwise a hidden prompt |
| `--concurrency` | `CRAWLER_CONCURRENCY` | 3 |
| `--interval` | `CRAWLER_INTERVAL` | 15 seconds |
| `--image` | `CRAWLER_IMAGE` | `ghcr.io/lighthouse-search/lighthouse-crawler:latest` |

Configures the crawler. It doesn't need Docker:

1. Re-runs itself under `sudo` if it isn't already root (the crawler directory is under `/etc`).
2. Writes the settings to `.env` and the key to `crawler.key` in the crawler directory, then prints the public key so you can check it matches the server's config.
3. If `install` has been run, pulls the image given with `--image` (if any) and restarts the agent service. Otherwise it tells you to run `install`.

It's safe to run again. `--host` and `--id` are needed every time (values already in `.env` aren't reused); the other settings, and the installed key, are kept if you don't pass them. On non-Linux systems, start the agent with `crawler run` afterwards.

### `crawler run`

```
lighthouse crawler run [--image <image>]
```

`--image` runs a different crawl image (e.g. a local build, `lighthouse-crawler:local`) for this run only, without changing `CRAWLER_IMAGE` in `.env`.

Runs the agent in the foreground. This is what the systemd service runs. The agent:

- Pulls the crawl image when it starts, so a restart picks up a newer one. If the pull fails, it uses the local copy.
- Claims jobs from `/api/native-v1/crawler/queue`, signing each request with the crawler key (keyid `crawler:<id>`).
- Starts each job in a new container on the isolated `lighthouse-crawl` network. The container is read-only, has every Linux capability dropped, is limited to 1 CPU and 1 GiB, and is removed when it exits.
- Kills a container that runs longer than `CRAWLER_TIMEOUT`.
- On Linux, applies firewall rules before every job so containers can only reach the public internet and the Lighthouse server. If the rules can't be applied, it doesn't start any containers.
- On Ctrl-C or SIGTERM, removes its containers and exits.

It must run as root on Linux, because it manages iptables.

### `crawler start` / `stop` / `status` / `logs`

Manage the `lighthouse-crawler` systemd service (Linux only):

- `start` restarts the service. Use it after editing `.env`.
- `stop` stops it, which also removes its containers.
- `status` shows `systemctl status`.
- `logs` follows the journal. Each container's output is prefixed with `[job <id>]`.

### Crawler VPS files

The crawler directory is `/etc/lighthouse/crawler` when running as root on Linux. Otherwise it's `$XDG_CONFIG_HOME/lighthouse/crawler`, `~/.config/lighthouse/crawler`, or `%APPDATA%\lighthouse\crawler` on Windows. Override it with `LIGHTHOUSE_CRAWLER_DIR`.

| File | Contents |
| --- | --- |
| `.env` | `LIGHTHOUSE_HOST`, `CRAWLER_ID`, `CRAWLER_CONCURRENCY`, `CRAWLER_INTERVAL`, `CRAWLER_TIMEOUT` (seconds, default 120), `CRAWLER_IMAGE` |
| `crawler.key` | The crawler's private key (base64 ed25519 seed), readable only by root. |

## Code

| File | Contents |
| --- | --- |
| [mod.rs](mod.rs) | The clap command definitions. |
| [crawl.rs](crawl.rs) | `crawl`, `crawl list` and `crawl remove`. |
| [pages.rs](pages.rs) | `pages list` and `pages remove`. |
| [account.rs](account.rs) | `create-account` and `reset-password`. |
| [crawler.rs](crawler.rs) | `crawler keygen`, `install`, `setup`, and the service commands. |
| [profiles.rs](profiles.rs) | `profiles import`, `profiles clear`. |
| [crawler_agent.rs](crawler_agent.rs) | `crawler run`: claiming jobs, minting tokens, running containers. |
| [crawler_network.rs](crawler_network.rs) | The isolated container network and its firewall rules. |
| [system.rs](system.rs) | Running commands, installing Docker, getting root, asking yes/no questions. |

Crawl tokens and crawler keys are in [globals/crawl_token.rs](../globals/crawl_token.rs). The request signing is in [globals/http_signature.rs](../globals/http_signature.rs).
