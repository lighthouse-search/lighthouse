// The signed-in device's credentials, kept in localStorage.
//
// Signing in generates an ed25519 keypair in the browser, sends the public key
// with the email and password, and keeps the private key here alongside the
// device id the server hands back. `api()` signs every request with them (RFC
// 9421 HTTP Message Signatures). The private key never leaves the browser.

import { generateDeviceKeyPair, type Credentials } from "@oracularhades/lighthouse";
import { api } from "@/lib/api";

const AUTH_STORAGE_KEY = "auth";

interface StoredAuth {
  device_id: string;
  private_key: string;
}

function readStoredAuth(): StoredAuth | null {
  if (typeof localStorage === "undefined") {
    return null;
  }

  try {
    const auth = JSON.parse(localStorage.getItem(AUTH_STORAGE_KEY) ?? "null") as StoredAuth | null;
    return auth?.device_id && auth.private_key ? auth : null;
  } catch {
    return null;
  }
}

/** Credentials in the shape `Lighthouse()` expects, or null when signed out. */
export function readCredentials(): Credentials | null {
  const auth = readStoredAuth();
  return auth ? { deviceid: auth.device_id, privatekey: auth.private_key } : null;
}

export function isSignedIn(): boolean {
  return readStoredAuth() !== null;
}

/** Forget this browser's credentials without telling the server (e.g. once it has rejected them). */
export function clearCredentials(): void {
  localStorage.removeItem(AUTH_STORAGE_KEY);
}

function storeAuth(auth: StoredAuth): void {
  localStorage.setItem(AUTH_STORAGE_KEY, JSON.stringify(auth));
}

export async function signIn(email: string, password: string): Promise<void> {
  const keys = await generateDeviceKeyPair();
  const { device_id } = await api().auth.signin({ email, password, public_key: keys.publicKeyBase64 });
  storeAuth({ device_id, private_key: keys.privateKeyPkcs8Base64 });
}

export async function signUp(email: string, password: string, name?: string): Promise<void> {
  const keys = await generateDeviceKeyPair();
  const { device_id } = await api().auth.signup({ email, password, name, public_key: keys.publicKeyBase64 });
  storeAuth({ device_id, private_key: keys.privateKeyPkcs8Base64 });
}

/** Sign this device out on the server, then forget its credentials. */
export async function signOut(): Promise<void> {
  try {
    await api().auth.signout();
  } catch {
    // Already signed out on the server (or unreachable); forget the credentials regardless.
  }
  clearCredentials();
}

/** Where to send someone after they sign in: `?redirect=` if it's a path on this site, otherwise search. */
export function redirectTarget(): string {
  const redirect = new URLSearchParams(window.location.search).get("redirect");
  // Only same-site paths, so a crafted link can't bounce someone to another site after signing in.
  return redirect && redirect.startsWith("/") && !redirect.startsWith("//") ? redirect : "/search";
}

/** The sign-in page, returning here afterwards. */
export function signInHref(): string {
  if (typeof window === "undefined") {
    return "/signin";
  }
  return `/signin?${new URLSearchParams({ redirect: window.location.pathname + window.location.search })}`;
}
