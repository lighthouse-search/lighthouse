Thanks Claude for the summary:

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
