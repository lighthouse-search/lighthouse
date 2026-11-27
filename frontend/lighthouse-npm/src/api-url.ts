import { getCredentials } from "./credentials.js";

// Only the env lookup below is needed; avoids depending on @types/node.
declare const process: { env: Record<string, string | undefined> };

/**
 * Base URL for the Lighthouse API, in precedence order:
 *   1. `custom_api` in localStorage — set from the frontend's developer settings.
 *   2. `NEXT_PUBLIC_api_endpoint` — a build/dev-time origin override (e.g.
 *      http://localhost:4459 during local development).
 *   3. The current origin's `/api/native-v1` — the normal in-browser case.
 *   4. `endpoint` from the credentials — non-browser consumers.
 */
export function getApiURL(): string {
  if (typeof localStorage !== "undefined") {
    const custom = localStorage.getItem("custom_api");
    if (custom) {
      return removeTrailingSlash(new URL(custom).href);
    }
  }

  // Bundlers inline NEXT_PUBLIC_* at build time; `process` itself may not exist.
  const override = typeof process !== "undefined" ? process.env.NEXT_PUBLIC_api_endpoint : undefined;
  if (override) {
    return removeTrailingSlash(new URL("/api/native-v1", override).href);
  }

  if (typeof window !== "undefined") {
    return removeTrailingSlash(new URL(`${window.location.protocol}//${window.location.host}/api/native-v1`).href);
  }

  const endpoint = getCredentials()?.endpoint;
  if (endpoint) {
    return removeTrailingSlash(endpoint);
  }

  throw new Error("Could not determine the Lighthouse API URL: no custom endpoint, no window, and no credentials.endpoint.");
}

function removeTrailingSlash(href: string): string {
  return href.endsWith("/") ? href.slice(0, -1) : href;
}
