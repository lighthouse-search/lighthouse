# CLAUDE.md — Lighthouse frontend

See README.md for the layout. TypeScript (strict), App Router (`src/app/`), exported statically.

## Conventions

- Components are PascalCase `.tsx` files in `src/components/`, flat, each next
  to its stylesheet if it has one. Routes live in `src/app/<route>/page.tsx`;
  logic that isn't a component goes in `src/lib/`.
- `page.tsx` is a server component that exports the route's `metadata` (its
  title). If the page needs state, effects or event handlers, that goes in a
  `"use client"` component beside it (e.g. `app/signin/SignIn.tsx`), which
  `page.tsx` renders. Components that use hooks or handlers start with
  `"use client"`.
- It's a static export (no Node in production), so query strings are only
  known in the browser: anything that calls `useSearchParams()` must be inside
  a `<Suspense>` boundary or `next build` fails (see `SearchInput`, `Query`).
  Routing hooks come from `next/navigation`, not `next/router`.
- Every `.css` file is global and imported from `src/app/layout.tsx`, in
  cascade order, not from the component that uses it.

### Legacy patterns you'll see (don't propagate these in new code)
- Per-component plain `.css` files.
- Hand-rolled utility classes in `src/styles/global.css` (`row_gap_6`,
  `column_gap_10`, `column`, `row`, `surface_subtle`, etc.).
- Inline CSS custom properties / ad-hoc color values.

## Styling: prefer Tailwind for new work

Tailwind is set up (`@import "tailwindcss"` in `src/styles/global.css`). For
**new** components and edits:

- **Use Tailwind utility classes wherever possible** instead of writing new CSS
  files or adding to `global.css`.
- Reach for a separate `.css` file only when Tailwind genuinely can't express it
  (complex selectors, keyframes, third-party overrides).
- When touching legacy components, it's fine to migrate the styles you're already
  editing over to Tailwind, but don't do sweeping unrelated rewrites unless asked.

When in doubt about a changing convention, ask rather than assuming the existing
code is the intended pattern.

## API calls and signing in

- Call the API through `api()` in `src/lib/api.ts`, never `Lighthouse()`
  directly: it signs requests with the signed-in device's credentials and is
  the seam that swaps in the mock client.
- Credentials (device id + ed25519 private key) are managed by
  `src/lib/session.ts`. A request the server rejects comes back as a thrown
  `{ error: true, unauthorized: true }`; check with `isUnauthorized()` from
  `src/lib/errors.ts`.
- The client library is `lighthouse-npm/` (`file:` dependency, built by
  `npm run dev`/`build`). When you add or change a server endpoint, update its
  types in `lighthouse-npm/src/types.ts` and add it under `lighthouse-npm/src/api/`.

## Working without a server (mock data)

There isn't always a Lighthouse server / search backend to develop against, so
the frontend can serve fixtures instead. Fixtures live in `src/lib/mock/` and
match the real response shapes (`server/src/endpoints/native_api/`).

- Turn it on with `?mock=1` on any URL, the "Use mock data" checkbox in
  developer settings (Cmd/Ctrl+Shift+E), or `NEXT_PUBLIC_mock_data="true"` in
  `.env.local`. `?mock=0` turns it off.
- Search-box scenarios: `mock:empty`, `mock:error`, `mock:slow`, `mock:many`.
- Signing in/up in mock mode accepts anything.
- If a page needs an endpoint the mock client doesn't implement yet, add it to
  `mock_client` in `src/lib/mock/index.ts` (the `Api` type makes it a compile
  error to forget).
