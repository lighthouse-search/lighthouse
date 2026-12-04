*This repo is very much in-development, but prototype indexing and search works.*

# Lighthouse

With a concern of search engines being controlled by a handful of companies ([theguardian.com: Google facilitated Russia and China’s censorship requests](https://www.theguardian.com/world/2025/feb/15/google-helped-facilitate-russia-china-censorship-requests)) I've started building Lighthouse as an open-source Search Engine.

## Dev setup
Instructions for starting Lighthouse: [setup.md](/docs/setup.md).

## Screenshots
<img width="2880" height="1570" alt="Screenshot 2026-12-04 at 15-01-38 Lighthouse" src="https://github.com/user-attachments/assets/5804d05d-f3d9-4926-b82c-4f73858c342e" />
<img width="2880" height="1570" alt="Screenshot 2026-12-04 at 15-01-27 Lighthouse" src="https://github.com/user-attachments/assets/5492e027-ff72-4c78-9cf8-c0f934e9cf2c" />
<img width="2880" height="1570" alt="Screenshot 2026-12-04 at 15-00-50 Lighthouse" src="https://github.com/user-attachments/assets/cf8d47db-9999-4283-b43a-5820e4a18ba0" />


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
