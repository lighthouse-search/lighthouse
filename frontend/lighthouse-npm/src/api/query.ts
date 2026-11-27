import { getApiURL } from "../api-url.js";
import { objectToParams } from "../params.js";
import { getRequest, requestJson } from "../request.js";
import type { QueryListResponse } from "../types.js";

/** Search the index. */
async function list(query: string, filter?: unknown): Promise<QueryListResponse> {
  const params = objectToParams({ query, filter: filter ? JSON.stringify(filter) : null });
  return requestJson<QueryListResponse>(`${getApiURL()}/query/list?${params}`, getRequest());
}

const query = { list };
export default query;
