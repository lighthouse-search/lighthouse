// Shapes returned by the Lighthouse server. These mirror the Rust types in
// server/src/structs.rs and the handlers in server/src/endpoints/, so if you
// change a response there, change it here too.

/** Credentials for a signed-in device. */
export interface Credentials {
  /** Device id from sign-in; travels as the RFC 9421 `keyid` signature parameter. */
  deviceid: string;
  /** ed25519 private key as base64-encoded PKCS#8 DER (WebCrypto `exportKey("pkcs8", ...)`). */
  privatekey: string;
  /** API base URL, for non-browser consumers (see api-url.ts). */
  endpoint?: string | null;
  /** Extra `fetch` options applied to every request (e.g. `{ cache: "reload" }`). Can't change what's signed. */
  fetch_properties?: Omit<RequestInit, "body" | "method"> | null;
}

/** An error response. Requests throw these rather than returning them. */
export interface ApiError {
  error: true;
  message?: string;
  unauthorized?: boolean;
  not_found?: boolean;
}

/** `POST /auth/signin` and `/auth/signup` — the new device's id, to sign with. */
export interface SignInResponse {
  ok: boolean;
  account_id: string;
  device_id: string;
}

export interface OkResponse {
  ok: boolean;
}

/** `GET /instance` — the instance's [access] settings. */
export interface Instance {
  ok: boolean;
  require_signin: boolean;
  allow_signup: boolean;
}

/** `Accounts_me` in server/src/structs.rs. */
export interface Account {
  id: string;
  name: string | null;
  username: string | null;
  profile_pic: string | null;
  pronouns: string[];
  created: number | null;
  email: string | null;
}

/** `SearchResult` in server/src/structs.rs. */
export interface SearchResult {
  url: string;
  title: string | null;
  text: string | null;
  /** Ranges of `text` that match the search, as [start, end) offsets into it (JavaScript string indices). */
  highlights?: [number, number][];
  favicon: string | null;
}

/** `GET /query/list`. */
export interface QueryListResponse {
  ok: boolean;
  data: SearchResult[];
  stats: {
    total: number;
    took: number;
  };
}

export interface DataResponse<T> {
  ok: boolean;
  data: T;
}

/** A crawl job from `GET /admin/index/job/list`. */
export interface IndexJob {
  id: string;
  status: string;
  urls: string[];
  created: number;
}

/** One action for `POST /admin/index/job/update`. */
export type IndexJobAction =
  | { action: "create"; url: string[] }
  | { action: "delete"; id: string };
