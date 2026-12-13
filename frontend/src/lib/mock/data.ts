import type { Account, InstanceImage, Profile } from "@oracularhades/lighthouse";

// Fixture data for offline/no-server development. Shapes here mirror what the
// API actually returns (see server/src/endpoints/native_api/query.rs), so components can be
// built against mock data and keep working against a real server.

// Each entry matches the `SearchResult` struct the server serialises:
// { url, title, text, favicon }. `tags` is mock-only — it widens what a result
// matches so queries like "rust" or "search engine" feel like real hits.
export interface MockResult {
    url: string;
    title: string;
    text: string;
    tags?: string[];
}

const results: MockResult[] = [
    {
        url: "https://doc.rust-lang.org/book/ch13-01-closures.html",
        title: "Closures: Anonymous Functions that Capture Their Environment",
        text: "Rust's closures are anonymous functions you can save in a variable or pass as arguments to other functions. Unlike functions, closures can capture values from the scope in which they're defined.",
        tags: ["rust", "closures", "programming", "docs"]
    },
    {
        url: "https://docs.rs/axum/latest/axum/",
        title: "axum — ergonomic and modular web framework built with Tokio",
        text: "axum is a web application framework that focuses on ergonomics and modularity. Route requests to handlers with a macro-free API, declaratively parse requests using extractors, and use a simple and predictable error handling model.",
        tags: ["rust", "axum", "web", "server", "tokio"]
    },
    {
        url: "https://tokio.rs/tokio/tutorial/async",
        title: "Async in depth | Tokio",
        text: "Tokio is an asynchronous runtime for the Rust programming language. At a high level it provides a multi-threaded runtime for executing asynchronous code, an asynchronous version of the standard library, and a large ecosystem of libraries.",
        tags: ["rust", "tokio", "async", "runtime"]
    },
    {
        url: "https://opensearch.org/docs/latest/query-dsl/full-text/match-phrase/",
        title: "Match phrase query - OpenSearch Documentation",
        text: "Use the match_phrase query to match documents that contain an exact phrase in the specified order. Unlike the match query, the terms must appear next to each other unless a slop value is provided.",
        tags: ["opensearch", "search", "query", "elasticsearch", "docs"]
    },
    {
        url: "https://opensearch.org/docs/latest/search-plugins/searching-data/highlight/",
        title: "Highlighting search terms - OpenSearch",
        text: "Highlighting emphasises the search term in the results so users can see why a document matched. OpenSearch supports the unified, plain, and fast vector highlighters.",
        tags: ["opensearch", "search", "highlight", "relevance"]
    },
    {
        url: "https://en.wikipedia.org/wiki/Web_crawler",
        title: "Web crawler - Wikipedia",
        text: "A web crawler, sometimes called a spider or spiderbot, is an internet bot that systematically browses the World Wide Web and is typically operated by search engines for the purpose of web indexing.",
        tags: ["crawler", "crawling", "search engine", "indexing", "spider"]
    },
    {
        url: "https://en.wikipedia.org/wiki/Search_engine_indexing",
        title: "Search engine indexing - Wikipedia",
        text: "Search engine indexing is the collecting, parsing, and storing of data to facilitate fast and accurate information retrieval. Index design incorporates interdisciplinary concepts from linguistics, mathematics, informatics, and computer science.",
        tags: ["search engine", "indexing", "information retrieval", "index"]
    },
    {
        url: "https://www.robotstxt.org/robotstxt.html",
        title: "About /robots.txt",
        text: "Web site owners use the /robots.txt file to give instructions about their site to web robots; this is called The Robots Exclusion Protocol. A crawler should fetch it before requesting any other resource on the host.",
        tags: ["crawler", "crawling", "robots", "politeness"]
    },
    {
        url: "https://developer.mozilla.org/en-US/docs/Web/HTML/Element/meta",
        title: "<meta>: The metadata element - HTML | MDN",
        text: "The <meta> HTML element represents metadata that cannot be represented by other meta-related elements. Open Graph tags such as og:title and og:description are commonly consumed by crawlers to build result snippets.",
        tags: ["html", "metadata", "opengraph", "mdn", "crawling"]
    },
    {
        url: "https://ogp.me/",
        title: "The Open Graph protocol",
        text: "The Open Graph protocol enables any web page to become a rich object in a social graph. To turn your web pages into graph objects, add basic metadata such as og:title, og:type, og:image and og:url to your page.",
        tags: ["opengraph", "metadata", "og:title", "og:description", "html"]
    },
    {
        url: "https://nextjs.org/docs/app/building-your-application/routing",
        title: "Routing Fundamentals | Next.js",
        text: "The skeleton of every application is routing. This page introduces the fundamental concepts for routing on the web and how to handle routing in Next.js with the App Router and the Pages Router.",
        tags: ["nextjs", "react", "frontend", "routing", "docs"]
    },
    {
        url: "https://react.dev/reference/react/useEffect",
        title: "useEffect – React",
        text: "useEffect is a React Hook that lets you synchronise a component with an external system. Effects run after the browser paints the screen, and their cleanup function runs before the effect re-runs and when the component unmounts.",
        tags: ["react", "hooks", "useeffect", "frontend", "javascript"]
    },
    {
        url: "https://tailwindcss.com/docs/utility-first",
        title: "Utility-First Fundamentals - Tailwind CSS",
        text: "Traditionally, whenever you need to style something on the web, you write CSS. Using utility classes you build components from a constrained set of primitives, which avoids inventing class names and keeps CSS from growing linearly with your app.",
        tags: ["tailwind", "css", "frontend", "styling", "docs"]
    },
    {
        url: "https://kubernetes.io/docs/concepts/workloads/controllers/deployment/",
        title: "Deployments | Kubernetes",
        text: "A Deployment provides declarative updates for Pods and ReplicaSets. You describe a desired state in a Deployment, and the Deployment Controller changes the actual state to the desired state at a controlled rate.",
        tags: ["kubernetes", "k8s", "deployment", "devops", "docs"]
    },
    {
        url: "https://docs.docker.com/build/building/multi-stage/",
        title: "Multi-stage builds | Docker Docs",
        text: "Multi-stage builds are useful to anyone who has struggled to optimise Dockerfiles while keeping them easy to read and maintain. Use multiple FROM statements and copy only the artefacts you need into the final image.",
        tags: ["docker", "dockerfile", "build", "devops", "containers"]
    },
    {
        url: "https://docs.github.com/en/actions/using-workflows/workflow-syntax-for-github-actions",
        title: "Workflow syntax for GitHub Actions - GitHub Docs",
        text: "A workflow is a configurable automated process made up of one or more jobs. You must create a YAML file to define your workflow configuration, stored in the .github/workflows directory of your repository.",
        tags: ["github", "actions", "ci", "yaml", "devops"]
    },
    {
        url: "https://bsky.app/profile/jcsalterego.bsky.social",
        title: "Jeremy — Bluesky",
        text: "Posts, replies and reposts from an account on the AT Protocol network. Bluesky is an open social network built on top of a federated protocol, where accounts are addressed by DID.",
        tags: ["bluesky", "atproto", "social", "did"]
    },
    {
        url: "https://atproto.com/guides/lexicon",
        title: "Lexicon - AT Protocol",
        text: "Lexicon is a schema definition language used to describe the records, HTTP endpoints, and event stream messages used in the AT Protocol. Its purpose is to enable global semantic interoperability between applications.",
        tags: ["atproto", "bluesky", "lexicon", "protocol", "docs"]
    },
    {
        url: "https://public.api.bsky.app/xrpc/app.bsky.actor.getProfiles",
        title: "app.bsky.actor.getProfiles — public AppView API",
        text: "Get detailed profile views of multiple actors. Accepts up to 25 actors per call, identified by handle or DID, and returns follower counts, description, avatar and banner.",
        tags: ["bluesky", "atproto", "api", "xrpc", "profiles"]
    },
    {
        url: "https://www.postgresql.org/docs/current/textsearch-intro.html",
        title: "PostgreSQL: Documentation: Full Text Search",
        text: "Full Text Searching in PostgreSQL provides the capability to identify natural-language documents that satisfy a query, and optionally to sort them by relevance to the query using ts_rank.",
        tags: ["postgres", "sql", "full text search", "database", "docs"]
    },
    {
        url: "https://redis.io/docs/latest/develop/data-types/sorted-sets/",
        title: "Redis sorted sets | Docs",
        text: "A Redis sorted set is a collection of unique strings ordered by an associated score. Sorted sets are useful for leaderboards, rate limiting, and priority queues where you need to pop the lowest scoring member.",
        tags: ["redis", "queue", "database", "sorted sets", "docs"]
    },
    {
        url: "https://developer.mozilla.org/en-US/docs/Web/API/Fetch_API/Using_Fetch",
        title: "Using the Fetch API - Web APIs | MDN",
        text: "The Fetch API provides a JavaScript interface for making HTTP requests and processing the responses. Fetch returns a Promise that resolves as soon as the server responds with headers, before the body has been read.",
        tags: ["fetch", "javascript", "http", "mdn", "api"]
    },
    {
        url: "https://developer.mozilla.org/en-US/docs/Web/HTTP/CORS",
        title: "Cross-Origin Resource Sharing (CORS) - HTTP | MDN",
        text: "Cross-Origin Resource Sharing is an HTTP-header based mechanism that allows a server to indicate any origins other than its own from which a browser should permit loading resources.",
        tags: ["cors", "http", "browser", "security", "mdn"]
    },
    {
        url: "https://web.dev/articles/vitals",
        title: "Web Vitals | Articles | web.dev",
        text: "Web Vitals is an initiative to provide unified guidance for quality signals that are essential to delivering a great user experience on the web. Core Web Vitals are LCP, INP, and CLS.",
        tags: ["performance", "web vitals", "frontend", "google"]
    },
    {
        url: "https://news.ycombinator.com/item?id=38507541",
        title: "Show HN: I built a search engine for my own bookmarks",
        text: "I got tired of not being able to find pages I'd already read, so I wrote a crawler that fetches everything I bookmark, extracts the readable text, and pushes it into a local index. Discussion covers ranking, dedupe and storage cost.",
        tags: ["hacker news", "search engine", "crawler", "show hn", "bookmarks"]
    },
    {
        url: "https://blog.cloudflare.com/rate-limiting-anti-ddos/",
        title: "How we built rate limiting that scales",
        text: "Rate limiting protects origins from abusive traffic. This post walks through sliding window counters, why fixed windows produce bursty edges at the boundary, and how counters are replicated across our edge network.",
        tags: ["rate limiting", "cloudflare", "networking", "scaling", "infrastructure"]
    },
    {
        url: "https://sqlite.org/fasterthanfs.html",
        title: "35% Faster Than The Filesystem",
        text: "SQLite reads and writes small blobs (for example, thumbnail images) 35% faster than the same blobs can be read from or written to individual files on disk using fread() or fwrite().",
        tags: ["sqlite", "database", "performance", "filesystem", "benchmark"]
    },
    {
        url: "https://danluu.com/percentile-latency/",
        title: "Latency implications of virtual memory",
        text: "Tail latency matters more than the average. If a page render fans out to twenty backend calls, a 99th percentile of 100ms means most renders will contain at least one slow call, and the user experiences the slowest one.",
        tags: ["latency", "performance", "tail latency", "engineering", "blog"]
    }
];

// `account.me()` — enough for the topbar and settings page to render. Matches `Accounts_me` in server/src/structs.rs.
const account: Account = {
    id: "mock-user-0001",
    name: "Mock User",
    username: null,
    email: "mock@example.com",
    profile_pic: "/profile-pictures/1.png",
    pronouns: [],
    created: 1764201600000
};

// `query.profile()` — Wikipedia profiles, keyed by the search that names them. Matches `Profile` in
// server/src/globals/wikipedia.rs.
const profiles: Record<string, Profile> = {
    "kendrick lamar": {
        title: "Kendrick Lamar",
        description: "American rapper and songwriter (born 1987)",
        extract: "Kendrick Lamar Duckworth is an American rapper and songwriter. Rooted in West Coast hip-hop, his music features conscious, introspective lyrics, with political criticism and social commentary concerning African-American culture. Music journalists have listed Lamar among the greatest rappers of all time.",
        image: "https://upload.wikimedia.org/wikipedia/commons/thumb/1/18/KendrickSZASPurs230725-144_%28cropped%29_desaturated.jpg/330px-KendrickSZASPurs230725-144_%28cropped%29_desaturated.jpg",
        url: "https://en.wikipedia.org/wiki/Kendrick_Lamar",
        facts: [
            { label: "Born", value: "June 17, 1987, Compton (age 39)", links: [] },
            { label: "Birth name", value: "Kendrick Lamar Duckworth", links: [] },
            { label: "Other names", value: "K.Dot • Oklama • King Kendrick • Kung Fu Kenny", links: [] },
            { label: "Occupations", value: "rapper, songwriter, record producer, pop singer, composer", links: [] }
        ],
        born: 550886400000,
        died: null,
        dead: false,
        spouses: [],
        children: [],
        parents: [],
        members: []
    },
    "rust": {
        title: "Rust",
        description: "General-purpose programming language",
        extract: "Rust is a general-purpose programming language emphasizing performance, type safety, concurrency, and memory safety.",
        image: null,
        url: "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        facts: [
            { label: "Founded", value: "2015", links: [] }
        ],
        born: null,
        died: null,
        dead: false,
        spouses: [],
        children: [],
        parents: [],
        members: []
    }
};

// `instance.get()`'s message of the day — `[motd] content` in the config. Lines starting "- " become bullet points.
const motd = `This instance is a demo. Due to resource constraints, only certain websites are indexed.

Indexed websites:
- Wikipedia (partial)
- example.com
- idunno.org

Example queries:
- "Barry Dorrans"
- "idunno"
- "Wikipedia"
- "aespa"
- "blackpink"`;

// `instance.get()`'s background photo — `[image]` in the config.
const image: InstanceImage = {
    image: "https://images.unsplash.com/photo-1553563777-e7f319af6b47?q=80&w=1770&auto=format&fit=crop&ixlib=rb-4.1.0&ixid=M3wxMjA3fDB8MHxwaG90by1wYWdlfHx8fGVufDB8fHx8fA%3D%3D",
    credit_link: "https://unsplash.com/photos/gray-seal-rHmn-CYiMlo",
    credit_name: "Shannon VanDenHeuvel"
};

export { results, account, profiles, motd, image };
