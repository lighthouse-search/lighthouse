// Offline mock API.
//
// Lets the frontend be developed without a running Lighthouse server or search
// backend. Call sites go through `api()` in @/lib/api, which returns this mock
// client instead of the real `Lighthouse()` client when mock mode is on.
//
// Turning it on (any one of these):
//   - Developer settings dialog -> "Use mock data" (Cmd/Ctrl+Shift+E)
//   - Add `?mock=1` to any URL (persists; `?mock=0` turns it back off)
//   - Set NEXT_PUBLIC_mock_data="true" in .env.local (always on for that build)
//
// Simulating states — put one of these anywhere in the search query:
//   mock:empty   no results
//   mock:error   the request rejects, so the error view renders
//   mock:slow    a 4s response, for watching the loading state
//   mock:many    120 results, for scrolling/perf
// The token is stripped before matching, so "axum mock:slow" still searches "axum".
//
// Signing in/up accepts any email and password and hands back a mock device.

import type { QueryListResponse, QueryProfileResponse, SearchResult } from "@oracularhades/lighthouse";
import type { Api } from "@/lib/api";
import { account, image, motd, profiles, results, type MockResult } from "./data";

const STORAGE_KEY = "mock_data";

// `?mock=1` is applied once per page load, then remembered in localStorage so
// client-side navigations (which don't re-read the param) stay in mock mode.
function apply_url_override(): void {
    if (typeof window === "undefined") { return; }

    const value = new URLSearchParams(window.location.search).get("mock");
    if (value == null) { return; }

    if (value == "0" || value == "false") {
        localStorage.removeItem(STORAGE_KEY);
    } else {
        localStorage.setItem(STORAGE_KEY, "true");
    }
}

export function mock_enabled(): boolean {
    if (process.env.NEXT_PUBLIC_mock_data == "true") { return true; }
    if (typeof window === "undefined") { return false; }

    apply_url_override();

    return localStorage.getItem(STORAGE_KEY) == "true";
}

export function set_mock_enabled(enabled: boolean): void {
    if (typeof window === "undefined") { return; }

    if (enabled) {
        localStorage.setItem(STORAGE_KEY, "true");
    } else {
        localStorage.removeItem(STORAGE_KEY);
    }
}

// True when mock mode is forced by the build, i.e. the UI toggle can't turn it off.
export function mock_forced(): boolean {
    return process.env.NEXT_PUBLIC_mock_data == "true";
}

function sleep(ms: number): Promise<void> {
    return new Promise((resolve) => setTimeout(resolve, ms));
}

function random_between(min: number, max: number): number {
    return Math.round(min + (Math.random() * (max - min)));
}

export const SCENARIOS = ["empty", "error", "slow", "many"] as const;
type Scenario = typeof SCENARIOS[number];

// Pulls `mock:<scenario>` out of the query and returns it alongside the real query.
function read_scenario(query: string): { scenario: Scenario | null; query: string } {
    let text = query ?? "";
    let scenario: Scenario | null = null;

    SCENARIOS.forEach((name) => {
        const token = `mock:${name}`;
        if (text.toLowerCase().includes(token)) {
            scenario = name;
            text = text.replace(new RegExp(token, "gi"), "");
        }
    });

    return { scenario, query: text.trim() };
}

// Crude stand-in for the search backend's scoring: title matches beat url/tag
// matches, which beat body matches, and every token has to hit something.
function score(result: MockResult, tokens: string[]): number {
    const title = (result.title ?? "").toLowerCase();
    const text = (result.text ?? "").toLowerCase();
    const url = result.url.toLowerCase();
    const tags = (result.tags ?? []).join(" ").toLowerCase();

    let total = 0;

    for (const token of tokens) {
        let token_score = 0;
        if (title.includes(token)) { token_score += 5; }
        if (tags.includes(token)) { token_score += 3; }
        if (url.includes(token)) { token_score += 2; }
        if (text.includes(token)) { token_score += 1; }

        // A token nothing matched means the document isn't a hit at all, which
        // is what makes typing nonsense fall through to the empty state.
        if (token_score == 0) { return 0; }

        total += token_score;
    }

    return total;
}

function favicon_for(url: string): string | null {
    try {
        return `${new URL(url).origin}/favicon.ico`;
    } catch {
        return null;
    }
}

// Strip the mock-only `tags` field so results match the server's response shape.
function to_result(result: MockResult): SearchResult {
    return {
        url: result.url,
        title: result.title ?? null,
        text: result.text ?? null,
        favicon: favicon_for(result.url)
    };
}

function search(query: string): SearchResult[] {
    const tokens = (query ?? "").toLowerCase().split(/\s+/).filter((token) => token.length > 0);

    // No query at all (e.g. /query with no `q`) shows the corpus as-is rather
    // than an empty page, which is more useful when poking at layout.
    if (tokens.length == 0) { return results.map(to_result); }

    return results
        .map((result) => ({ result, score: score(result, tokens) }))
        .filter((scored) => scored.score > 0)
        .sort((a, b) => b.score - a.score)
        .map((scored) => to_result(scored.result));
}

// Mirrors the /query/list response in server/src/endpoints/native_api/query.rs.
async function query_list(query: string, _filter?: unknown, page?: { from?: number; size?: number }): Promise<QueryListResponse> {
    const parsed = read_scenario(query);

    if (parsed.scenario == "slow") {
        await sleep(4000);
    } else {
        // Enough delay that the loading state is actually visible.
        await sleep(random_between(120, 340));
    }

    if (parsed.scenario == "error") {
        throw new Error("Mock: simulated API failure (query contained mock:error).");
    }

    let data = parsed.scenario == "empty" ? [] : search(parsed.query);

    if (parsed.scenario == "many") {
        const source = data.length > 0 ? data : results.map(to_result);
        const many: SearchResult[] = [];
        while (many.length < 120) {
            // Cycle the corpus, but keep urls/titles distinct so a long list
            // doesn't look like one row rendered 120 times.
            const result = source[many.length % source.length];
            const page = Math.floor(many.length / source.length) + 1;
            many.push({ ...result, url: `${result.url}#p${page}`, title: `${result.title} (${many.length + 1})` });
        }
        data = many;
    }

    const from = page?.from ?? 0;
    return {
        ok: true,
        data: data.slice(from, from + Math.min(page?.size ?? 100, 100)),
        stats: {
            total: data.length,
            took: random_between(3, 64)
        }
    };
}

// Mirrors /query/profile: "kendrick lamar" and "rust" have one (see `profiles` in ./data).
async function query_profile(query: string): Promise<QueryProfileResponse> {
    const parsed = read_scenario(query);
    await sleep(random_between(200, 500));

    if (parsed.scenario == "error") {
        throw new Error("Mock: simulated API failure (query contained mock:error).");
    }

    const key = parsed.query.toLowerCase().split(/\s+/).filter((word) => word.length > 0).join(" ");
    return { ok: true, data: profiles[key] ?? null };
}

// Mirrors /query/profile/image with a placeholder, so mock mode doesn't contact Wikimedia either.
async function query_profile_image(_url: string): Promise<Blob> {
    await sleep(random_between(60, 200));
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="330" height="200"><rect width="100%" height="100%" fill="#e5e5e5"/><text x="50%" y="50%" text-anchor="middle" dominant-baseline="middle" font-family="sans-serif" font-size="12" fill="#737373">Mock image</text></svg>`;
    return new Blob([svg], { type: "image/svg+xml" });
}

async function signed_in() {
    await sleep(random_between(200, 400));
    return { ok: true, account_id: account.id, device_id: "mock-device-0001" };
}

async function ok() {
    await sleep(random_between(60, 160));
    return { ok: true };
}

// Same surface as the real client (see `Api` in @/lib/api). Add to this as pages start using more endpoints.
export const mock_client: Api = {
    query: {
        list: query_list,
        profile: query_profile,
        profile_image: query_profile_image
    },
    account: {
        me: async () => {
            await sleep(random_between(60, 160));
            return { ok: true, data: { ...account } };
        },
        list: async () => {
            await sleep(random_between(60, 160));
            return { ok: true, data: [{ ...account }] };
        }
    },
    auth: {
        signin: signed_in,
        signup: signed_in,
        signout: ok,
        password_update: ok,
        password_reset_request: ok,
        password_reset: ok
    },
    instance: {
        get: async () => ({ ok: true, require_signin: false, allow_signup: true, motd, image })
    }
};
