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

/** `GET /instance` — the instance's [access] settings, message of the day and background photo. */
export interface Instance {
  ok: boolean;
  require_signin: boolean;
  allow_signup: boolean;
  /** `[motd] content` in the config: shown on the home page. Null when it's unset or blank. */
  motd: string | null;
  /** `[image]` in the config: the background photo (a default one if it sets none). Null when set to `image = ""`. */
  image: InstanceImage | null;
}

/** `[image]` in the config: the background photo, and who to credit for it (each null when unset or blank). */
export interface InstanceImage {
  image: string;
  credit_link: string | null;
  credit_name: string | null;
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
  /** The page of results asked for (see `query.list`). */
  data: SearchResult[];
  stats: {
    /** How many results there are altogether, across every page. */
    total: number;
    took: number;
  };
}

/** `Profile` in server/src/globals/wikipedia.rs: a Wikipedia article the search names. */
export interface Profile {
  title: string;
  description: string | null;
  /** The start of the article's first paragraph (up to three sentences), as plain text. */
  extract: string | null;
  /** On Wikimedia; load it through `query.profile_image()`, the server's proxy. */
  image: string | null;
  /** The Wikipedia article. */
  url: string;
  /** `links` are the names in the value, in its order, to link to a search for each ("Joe Biden", "Blackpink"), each
   * with what's in brackets after it ("since 2016"); empty for facts that aren't linked. */
  facts: { label: string; value: string; links: ProfileFactLink[] }[];
  /** When they were born, ms since the epoch (midnight UTC), if the day is known. */
  born: number | null;
  /** When they died, likewise; null if they're alive or the day isn't known. */
  died: number | null;
  /** Whether they've died (even if `died` is null because the day isn't known). */
  dead: boolean;
  /** Who they've married, shown under Born. */
  spouses: ProfileSpouse[];
  /** Their children, shown under their spouses. */
  children: ProfileChild[];
  /** Their father and mother, shown under their children. */
  parents: ProfileParent[];
  /** A group's members, past and present. */
  members: ProfileMember[];
}

export interface ProfileMember {
  /** Their Wikidata item. */
  id: string;
  name: string;
  /** The years they joined and left, if known. */
  start: number | null;
  end: number | null;
  /** A thumbnail on Wikimedia's image hosts, to load through `query.profile_image`. */
  image: string | null;
}

export interface ProfileParent {
  /** Their Wikidata item. */
  id: string;
  name: string;
}

export interface ProfileFactLink {
  name: string;
  note: string | null;
}

export interface ProfileSpouse {
  name: string;
  /** When they married and when it ended, as precisely as known: "April 4, 2008", "2015". */
  start: string | null;
  end: string | null;
}

export interface ProfileChild {
  /** Their Wikidata item. */
  id: string;
  name: string;
  /** Like a profile's; only for children with their own Wikipedia article. */
  born: number | null;
  died: number | null;
  dead: boolean;
  /** "age 12" (alive) or "aged 40" (at their death); null when their birth day isn't known. */
  age: string | null;
}

/** `GET /query/profile` — null when the search doesn't name an article. */
export interface QueryProfileResponse {
  ok: boolean;
  data: Profile | null;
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
