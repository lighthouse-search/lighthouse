import { getApiURL } from "../api-url.js";
import { objectToParams } from "../params.js";
import { fetch_wrapper, getRequest, requestJson } from "../request.js";
import type { QueryListResponse, QueryProfileResponse } from "../types.js";

/** Search the index. `page` picks which results (`from` onwards, `size` of them, up to 100); without it, the first 100. */
async function list(query: string, filter?: unknown, page?: { from?: number; size?: number }): Promise<QueryListResponse> {
  const params = objectToParams({ query, filter: filter ? JSON.stringify(filter) : null, from: page?.from, size: page?.size });
  return requestJson<QueryListResponse>(`${getApiURL()}/query/list?${params}`, getRequest());
}

/** The Wikipedia profile for a search, if it names an article (the server looks it up). */
async function profile(query: string): Promise<QueryProfileResponse> {
  const params = objectToParams({ query });
  return requestJson<QueryProfileResponse>(`${getApiURL()}/query/profile?${params}`, getRequest());
}

/**
 * A profile's image (`Profile.image`), through the server's Wikimedia image proxy. A Blob rather than a URL because
 * the request is signed, which an <img> can't do; show it with `URL.createObjectURL`.
 */
async function profile_image(url: string): Promise<Blob> {
  const params = objectToParams({ url });
  const response = await fetch_wrapper(`${getApiURL()}/query/profile/image?${params}`, getRequest());
  if (!response.ok) {
    throw new Error(`Couldn't load the profile image (${response.status})`);
  }
  return response.blob();
}

const query = { list, profile, profile_image };
export default query;
