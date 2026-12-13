import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The Rust server serves the frontend as pre-built static files (see
  // `frontend()` in server/src/routes.rs), so there is no Node runtime in
  // production — everything here must export statically. `next build` writes
  // the export to distDir.
  output: "export",
  distDir: "_static",
  // Allow dev resources (incl. /_next/webpack-hmr) to be requested when the
  // page is loaded from these hosts. Without this, Next 16 blocks the HMR
  // channel cross-origin and the browser never receives hot updates.
  allowedDevOrigins: ["127.0.0.1"],
  images: {
    unoptimized: true,
  },
  // Every page exports as <route>/index.html, which the server's ServeDir
  // resolves without needing an .html fallback.
  trailingSlash: true,
  // Everything the frontend builds from (including lighthouse-npm) is in this
  // directory; without this, the repo root's package.json makes Next guess.
  turbopack: {
    root: __dirname,
  },
  // The Rust server makes /opensearch.xml (the <link rel="search"> in app/layout.tsx), so in development it's passed
  // through to one, which builds the search URL from the X-Forwarded-* headers Next adds (pointing back at this dev
  // server). Rewrites don't exist in a static export, so this is dev only.
  ...(process.env.NODE_ENV === "development" && {
    async rewrites() {
      return [{ source: "/opensearch.xml", destination: `${process.env.LIGHTHOUSE_DEV_SERVER ?? "http://localhost:4459"}/opensearch.xml` }];
    },
  }),
};

export default nextConfig;
