import { getApiURL } from "../api-url.js";
import { getRequest, requestJson } from "../request.js";
import type { Instance } from "../types.js";

/** The instance's settings: whether signing in is required, whether signups are open, and the message of the day. */
async function get(): Promise<Instance> {
  return requestJson<Instance>(`${getApiURL()}/instance`, getRequest());
}

const instance = { get };
export default instance;
