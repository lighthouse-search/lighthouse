import type { ApiError } from "@oracularhades/lighthouse";

/** A readable message for anything a request can throw: an API error object, an Error, or a string. */
export function errorMessage(cause: unknown): string {
  if (typeof cause === "string") {
    return cause;
  }
  if (cause && typeof cause === "object" && "message" in cause && typeof cause.message === "string") {
    return cause.message;
  }
  return "Something went wrong.";
}

/** Whether the server rejected the request for not being signed in (or for credentials it no longer accepts). */
export function isUnauthorized(cause: unknown): boolean {
  return typeof cause === "object" && cause !== null && (cause as ApiError).unauthorized === true;
}
