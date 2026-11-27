import { getApiURL } from "../api-url.js";
import { getRequest, requestJson } from "../request.js";
import type { Instance } from "../types.js";

/** The instance's access settings: whether signing in is required, and whether signups are open. */
async function get(): Promise<Instance> {
  return requestJson<Instance>(`${getApiURL()}/instance`, getRequest());
}

const instance = { get };
export default instance;
