import { getApiURL } from "../api-url.js";
import { postRequest, requestJson } from "../request.js";
import type { OkResponse, SignInResponse } from "../types.js";

export interface SignInOptions {
  email: string;
  password: string;
  /** The new device's ed25519 public key, raw 32 bytes, base64 (see `generateDeviceKeyPair`). */
  public_key: string;
  /** Shown in a future device list, e.g. the browser's name. */
  device_name?: string;
}

export interface SignUpOptions extends SignInOptions {
  name?: string;
}

/** Sign in, enrolling `public_key` as a new device. Sign later requests with the returned `device_id`. */
async function signin(options: SignInOptions): Promise<SignInResponse> {
  return requestJson<SignInResponse>(`${getApiURL()}/auth/signin`, postRequest(options));
}

/** Create an account and sign in, enrolling `public_key` as its first device. */
async function signup(options: SignUpOptions): Promise<SignInResponse> {
  return requestJson<SignInResponse>(`${getApiURL()}/auth/signup`, postRequest(options));
}

/** Sign out the device whose credentials sign this request. */
async function signout(): Promise<OkResponse> {
  return requestJson<OkResponse>(`${getApiURL()}/auth/signout`, postRequest({}));
}

/** Change the password; the account's other devices are signed out. */
async function password_update(current_password: string, new_password: string): Promise<OkResponse> {
  return requestJson<OkResponse>(`${getApiURL()}/auth/password/update`, postRequest({ current_password, new_password }));
}

/** Email a password reset link. Answers ok whether or not the email has an account. */
async function password_reset_request(email: string): Promise<OkResponse> {
  return requestJson<OkResponse>(`${getApiURL()}/auth/password/reset/request`, postRequest({ email }));
}

/** Set a new password from an emailed reset token. Every device is signed out. */
async function password_reset(token: string, password: string): Promise<OkResponse> {
  return requestJson<OkResponse>(`${getApiURL()}/auth/password/reset`, postRequest({ token, password }));
}

const auth = { signin, signup, signout, password_update, password_reset_request, password_reset };
export default auth;
