*This repo is very much in-development, but prototype indexing and search works.*

# Lighthouse

With a concern for the freedom of information around the world, vital to healthy democracies, being controlled by a handful of companies ([theguardian.com: Google facilitated Russia and China’s censorship requests](https://www.theguardian.com/world/2025/feb/15/google-helped-facilitate-russia-china-censorship-requests)) - I built Lighthouse, a self-hostable search engine.

The idea is this search engine can be self-hosted by organisations or IT-admins in your local city/country, this guards information from being tampered at scale by financial interests. Lighthouse can also be used on internal intranets, keeping internal information within data governance.

## Dev setup
Instructions for starting Lighthouse: [setup.md](/docs/setup.md).

## Screenshots
![Lighthouse homepage](.readme-assets/homepage.png)
![Lighthouse query for "bsky.app" returning Bluesky results](.readme-assets/example-query-1.png)
![Lighthouse admin dashboard](.readme-assets/admin-dashboard-home.png)

## Services/packages
- ``server/`` ([Rust](https://www.rust-lang.org/)): Lighthouse main codebase/API, including accounts and sign-in.
- ``frontend/`` ([Next.js](https://nextjs.org/), [Typescript](https://www.typescriptlang.org/)): the Lighthouse frontend.
- ``frontend/lighthouse-npm`` ([Typescript](https://www.typescriptlang.org/)): NPM package for all Lighthouse frontend calls and for third-party developers to easily access Lighthouse APIs using the same code Lighthouse first-party software uses.
- ``crawling/`` (Python, Javascript): the crawler, which renders pages in Firefox and sends them to Lighthouse for indexing.
- ``sql/``: the database tables, and migrations for existing databases.

## Languages/Frameworks
- [Rust](https://www.rust-lang.org/)
- [Typescript](https://www.typescriptlang.org/)/Javascript/[Node.js](https://nodejs.org/)
- [Elasticsearch](https://www.elastic.co/elasticsearch) or [OpenSearch](https://opensearch.org/) (either can be used as the search backend; selected by an `[elasticsearch]` or `[opensearch]` section in the config)
- [Next.js](https://nextjs.org/)
- [RFC 9421 HTTP Message Signatures](https://www.rfc-editor.org/rfc/rfc9421) (ed25519) for authenticating requests, as in [Guard](https://github.com/oracularhades/guard)
- [Mariadb](https://mariadb.com/)
- Makefiles are used to build Lighthouse: [makefile](/makefile)

## TODO (before beta)
- Add comprehensive search filters.
- Add E-mail web client/service.
- Add file storage.
- Integrate Openstreetmap into /maps.
- Atprotocol login for federated identity, e.g. cross-server document sharing.
- Finish admin APIs.
- Remove (some) left-over Coastguard code.
- General code and comment clean-up.
- Admin permissions: the admin and account list APIs are open to any signed-in account.
- Mark crawl jobs that fail (or whose container times out) as failed, instead of leaving them `crawling`.