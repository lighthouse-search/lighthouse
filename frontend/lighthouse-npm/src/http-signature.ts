// RFC 9421 HTTP Message Signatures (ed25519) + RFC 9530 Content-Digest.
//
// From Guard's client library (web/guard-npm/src/http-signature.ts), trimmed to
// the per-request signature Lighthouse uses; keep the two in sync. The server
// verifies with server/src/globals/http_signature.rs (also from Guard). The
// device is identified by the `keyid` signature parameter, which carries the
// Lighthouse device id handed out at sign-in.

/** One covered component of the signature base: its name and resolved value. */
interface SignatureComponent {
  name: string;
  value: string;
}

/** Body types `fetch` accepts that we can digest. */
export type SignableBody = string | Uint8Array | ArrayBuffer | null | undefined;

export interface SignRequestOptions {
  method: string;
  url: string;
  body?: SignableBody;
  deviceId: string;
  privateKeyPkcs8Base64: string;
}

function subtle(): SubtleCrypto {
  return globalThis.crypto.subtle;
}

function base64ToBytes(base64: string): Uint8Array {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

function bytesToBase64(bytes: ArrayBuffer | Uint8Array): string {
  const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let binary = "";
  for (let i = 0; i < view.length; i++) {
    binary += String.fromCharCode(view[i]);
  }
  return btoa(binary);
}

/**
 * Import a device private key (base64-encoded PKCS#8 DER, as produced by
 * WebCrypto `exportKey("pkcs8", ...)`) for ed25519 signing.
 */
async function importPrivateKey(privateKeyPkcs8Base64: string): Promise<CryptoKey> {
  return subtle().importKey(
    "pkcs8",
    base64ToBytes(privateKeyPkcs8Base64) as unknown as BufferSource,
    { name: "Ed25519" },
    false,
    ["sign"]
  );
}

async function ed25519Sign(privateKey: CryptoKey, messageBytes: Uint8Array): Promise<Uint8Array> {
  const signature = await subtle().sign({ name: "Ed25519" }, privateKey, messageBytes as unknown as BufferSource);
  return new Uint8Array(signature);
}

/** RFC 9530 Content-Digest header value: `sha-256=:<base64 of SHA-256(body)>:` */
async function contentDigest(bodyBytes: Uint8Array): Promise<string> {
  const digest = await subtle().digest("SHA-256", bodyBytes as unknown as BufferSource);
  return `sha-256=:${bytesToBase64(digest)}:`;
}

function toBytes(body: SignableBody): Uint8Array | null {
  if (body == null) { return null; }
  if (typeof body === "string") { return new TextEncoder().encode(body); }
  if (body instanceof Uint8Array) { return body; }
  if (body instanceof ArrayBuffer) { return new Uint8Array(body); }
  // Fall back to string coercion for other body types.
  return new TextEncoder().encode(String(body));
}

/**
 * Build the RFC 9421 §2.5 signature base. `components` are already resolved into
 * `{ name, value }` pairs (in order); `paramsRaw` is the exact signature-params
 * value, emitted verbatim in the Signature-Input header.
 */
function buildSignatureBase(components: SignatureComponent[], paramsRaw: string): string {
  const lines = components.map(({ name, value }) => `"${name}": ${value}`);
  lines.push(`"@signature-params": ${paramsRaw}`);
  return lines.join("\n");
}

function signatureParams(componentNames: string[], created: number, deviceId: string): string {
  const inner = componentNames.map((name) => `"${name}"`).join(" ");
  return `(${inner});created=${created};keyid="${deviceId}";alg="ed25519"`;
}

/**
 * Produce the RFC 9421 headers to attach to a request. Content-Digest is
 * included only when there is a body.
 */
export async function signRequestHeaders({ method, url, body, deviceId, privateKeyPkcs8Base64 }: SignRequestOptions): Promise<Record<string, string>> {
  const target = new URL(url);
  const created = Math.floor(Date.now() / 1000);
  const bodyBytes = toBytes(body);

  const componentValues: SignatureComponent[] = [
    { name: "@method", value: method.toUpperCase() },
    { name: "@authority", value: target.host.toLowerCase() },
    { name: "@path", value: target.pathname },
    { name: "@query", value: target.search ? target.search : "?" },
  ];

  const headers: Record<string, string> = {};
  if (bodyBytes) {
    const digest = await contentDigest(bodyBytes);
    headers["Content-Digest"] = digest;
    componentValues.push({ name: "content-digest", value: digest });
  }

  const paramsRaw = signatureParams(componentValues.map((component) => component.name), created, deviceId);
  const base = buildSignatureBase(componentValues, paramsRaw);

  const privateKey = await importPrivateKey(privateKeyPkcs8Base64);
  const signature = await ed25519Sign(privateKey, new TextEncoder().encode(base));

  headers["Signature-Input"] = `sig1=${paramsRaw}`;
  headers["Signature"] = `sig1=:${bytesToBase64(signature)}:`;
  return headers;
}
