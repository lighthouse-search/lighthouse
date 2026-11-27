# Lighthouse frontend

The Lighthouse search frontend: Next.js (App Router), TypeScript, Tailwind.

## Developing

```sh
npm install
npm run dev        # https://localhost:5454, builds lighthouse-npm first
npm run typecheck
```

From the repo root, `make dev` starts this together with the API server. To
point the frontend at an API elsewhere, set `NEXT_PUBLIC_api_endpoint` (e.g.
`http://localhost:4459`), or use the developer settings dialog
(Cmd/Ctrl+Shift+E). With no server at all, turn on mock data (see CLAUDE.md).

In production there's no Node: `npm run build` writes a static export to
`_static/`, and the Rust server serves it alongside the API (`frontend()` in
server/src/routes.rs), so the frontend and API share an origin. A debug server
(`cargo run`) serves this checkout's `_static/`; set `LIGHTHOUSE_FRONTEND_DIR`
to serve one from elsewhere. Everything must work as a static export: no
`getServerSideProps`, API routes, rewrites or redirects.

## Layout

```
src/
  app/           one folder per route: page.tsx (+ its client component and stylesheet)
    layout.tsx     the root layout: imports every stylesheet; mounts the developer settings dialog
    search/        home page
    query/         search results
    settings/      account, password, preferences
    signin/, signup/, forgot-password/, reset-password/
  components/    PascalCase components, each next to its stylesheet
  lib/
    api.ts         `api()` — the API client (or the mock client)
    session.ts     the signed-in device's credentials; sign in/up/out
    mock/          offline fixtures
  styles/global.css
lighthouse-npm/  the API client library (@oracularhades/lighthouse)
```

## Signing in

Signing in generates an ed25519 keypair in the browser. The public key goes to
the server with the email and password, and becomes a device; the private key
stays in localStorage (`auth`). `api()` then signs every request with it (RFC
9421 HTTP Message Signatures, see lighthouse-npm/src/http-signature.ts). If the
server stops accepting a device (signed out elsewhere, password reset), the
topbar notices the 401 and forgets the credentials.
