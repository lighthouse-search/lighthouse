// Single entry point for API calls, so mock mode can be swapped in without
// every page knowing about it. Requests are signed with this browser's device
// credentials when it's signed in (see @/lib/session).

import { Lighthouse, type LighthouseClient } from "@oracularhades/lighthouse";
import { mock_client, mock_enabled } from "@/lib/mock";
import { readCredentials } from "@/lib/session";

/** The parts of the client the frontend uses (and the mock client implements). */
export type Api = Pick<LighthouseClient, "auth" | "account" | "query" | "instance">;

export function api(fetch_properties?: Omit<RequestInit, "body" | "method">): Api {
  if (mock_enabled()) { return mock_client; }

  const credentials = readCredentials();
  return Lighthouse(credentials ? { ...credentials, fetch_properties } : null);
}
