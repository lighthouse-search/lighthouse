import account from "./api/account.js";
import admin from "./api/admin.js";
import auth from "./api/auth.js";
import instance from "./api/instance.js";
import query from "./api/query.js";
import { getApiURL } from "./api-url.js";
import { setCredentials } from "./credentials.js";
import { fetch_wrapper } from "./request.js";
import type { Credentials } from "./types.js";

/** The Lighthouse API surface returned by `Lighthouse()`. */
export interface LighthouseClient {
  auth: typeof auth;
  account: typeof account;
  query: typeof query;
  admin: typeof admin;
  instance: typeof instance;
  /** Raw signed `fetch`, for endpoints this package does not wrap. */
  fetch_wrapper: typeof fetch_wrapper;
  getApiURL: typeof getApiURL;
}

/**
 * Entry point for the Lighthouse API.
 *
 * Pass credentials (from `auth.signin`) to sign this and every later request
 * with an RFC 9421 HTTP Message Signature:
 *
 *     Lighthouse({ deviceid, privatekey }).account.me()
 *
 * Pass `null` to stop signing (e.g. after signing out). Call it with no
 * arguments to reuse whatever was set before.
 */
export function Lighthouse(credentials?: Credentials | null): LighthouseClient {
  if (credentials !== undefined) {
    setCredentials(credentials);
  }

  return { auth, account, query, admin, instance, fetch_wrapper, getApiURL };
}

export { getCredentials } from "./credentials.js";
export { signRequestHeaders } from "./http-signature.js";
export type { SignRequestOptions } from "./http-signature.js";
export { generateDeviceKeyPair } from "./keys.js";
export type { DeviceKeyPair } from "./keys.js";
export type { SignInOptions, SignUpOptions } from "./api/auth.js";
export type {
  Account,
  ApiError,
  Credentials,
  DataResponse,
  IndexJob,
  IndexJobAction,
  Instance,
  InstanceImage,
  OkResponse,
  Profile,
  ProfileChild,
  ProfileMember,
  ProfileParent,
  ProfileFactLink,
  ProfileSpouse,
  QueryListResponse,
  QueryProfileResponse,
  SearchResult,
  SignInResponse,
} from "./types.js";
