import type { Credentials } from "./types.js";

// Credentials live in module scope: `Lighthouse(creds)` sets them once and every
// subsequent call reuses them. Callers that only need unauthenticated endpoints
// (searching on an open instance, signing in) just call `Lighthouse()` and
// nothing is signed.
let credentials: Credentials | null = null;

export function setCredentials(next: Credentials | null): void {
  credentials = next;
}

/** The credentials in effect, or null when unauthenticated. */
export function getCredentials(): Credentials | null {
  return credentials;
}
