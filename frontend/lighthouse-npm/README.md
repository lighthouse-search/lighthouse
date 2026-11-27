# @oracularhades/lighthouse

Client library for the [Lighthouse](../..) search server. TypeScript, no
runtime dependencies — it only needs `fetch` and WebCrypto.

## Usage

```ts
import { Lighthouse, generateDeviceKeyPair } from "@oracularhades/lighthouse";

// Unauthenticated endpoints: searching (on an instance without require_signin) and signing in.
const results = await Lighthouse().query.list("rust closures");

// Signing in enrols a new device key. Keep the private key; it never leaves the client.
const keys = await generateDeviceKeyPair();
const { device_id } = await Lighthouse().auth.signin({ email, password, public_key: keys.publicKeyBase64 });

// With credentials, every request is signed (RFC 9421 HTTP Message Signatures).
const lighthouse = Lighthouse({ deviceid: device_id, privatekey: keys.privateKeyPkcs8Base64 });
const { data: me } = await lighthouse.account.me();
```

`Lighthouse(credentials)` sets the credentials for this and all later calls;
`Lighthouse()` reuses whatever was set before, and `Lighthouse(null)` stops
signing.

### API

| Group      | Method                                                                                  |
| ---------- | --------------------------------------------------------------------------------------- |
| `auth`     | `signin`, `signup`, `signout`, `password_update`, `password_reset_request`, `password_reset` |
| `account`  | `me`, `list`                                                                            |
| `query`    | `list(query, filter?)`                                                                  |
| `admin`    | `index.job.list`, `index.job.update(actions)`                                           |
| `instance` | `get` — whether signing in is required, and whether signups are open                    |

Endpoints return the server's JSON. An error response (`{ error: true, ... }`)
is thrown rather than returned.

## Layout

```
src/
  index.ts           public surface — Lighthouse(), signing, keys, types
  types.ts           response shapes, mirroring server/src/structs.rs
  credentials.ts     the current credentials
  request.ts         fetch + signing + error handling
  http-signature.ts  RFC 9421 signatures, RFC 9530 Content-Digest (from Guard)
  keys.ts            ed25519 device keypairs
  api-url.ts         where the Lighthouse API lives
  params.ts          query-string encoding
  api/               one module per endpoint group
```

## Developing

```sh
npm install
npm run build      # emits dist/ with .d.ts
npm run typecheck
```

The frontend consumes this package through `file:lighthouse-npm` and builds it
as part of its own build, so there is nothing to do when working on the frontend.
