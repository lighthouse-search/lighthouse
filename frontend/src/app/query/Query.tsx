"use client";

import { Suspense, useEffect, useState, type ReactNode } from "react";
import Link from "next/link";
import { useSearchParams } from "next/navigation";
import type { SearchResult as Result } from "@oracularhades/lighthouse";
import AppShell from "@/components/AppShell";
import Loading from "@/components/Loading";
import MockBadge from "@/components/MockBadge";
import SearchInput from "@/components/SearchInput";
import SearchResult from "@/components/SearchResult";
import { api } from "@/lib/api";
import { errorMessage, isUnauthorized } from "@/lib/errors";
import { signInHref } from "@/lib/session";
// Unused while <BlueskyPosts/> below is commented out (an unused import fails `next build`).
// import BlueskyPosts from "../bluesky/BlueskyPosts";

function QueryLayout({ children }: { children: ReactNode }) {
  return (
    <AppShell className="query_search_container">
      <div className="search_row row align_items_unset column_gap_10 md:pl-8">
        <div className="query_search_results_outer row_gap_6">
          {/* Stays at the top of the page's scroll area (just under the topbar) while the results scroll under it,
              covering them with the page background and fading out below so they don't end at a hard line. */}
          <div className="sticky top-0 z-10 bg-white pt-2.5 pb-2 after:pointer-events-none after:absolute after:inset-x-0 after:top-full after:h-3 after:bg-linear-to-b after:from-white after:to-transparent after:content-['']">
            <div className="query_search_bar_container">
              <SearchInput className="query_search_bar_input" />
              {/* <IconButton icon="/icons/filter1.svg" aria-label="Filters" /> */}
            </div>
          </div>

          <MockBadge />

          <div className="query_search_results row_gap_6">
            {children}
          </div>
        </div>
      </div>
    </AppShell>
  );
}

function Message({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="mx-auto mt-[72px] flex max-w-[420px] flex-col items-center gap-2 px-4 text-center">
      <h2 className="text-xl font-bold">{title}</h2>
      {children}
    </div>
  );
}

type View =
  | { state: "loading" }
  | { state: "results"; results: Result[] }
  | { state: "error"; message: string; unauthorized: boolean };

/** Search results for ?q=. */
export default function Query() {
  // ?q= is only known in the browser (this is a static export), so the results render client-side; the
  // fallback keeps the page shell in the prerendered HTML.
  return (
    <Suspense fallback={<QueryLayout><Loading /></QueryLayout>}>
      <QueryResults />
    </Suspense>
  );
}

function QueryResults() {
  const query = useSearchParams().get("q") ?? "";
  const [view, setView] = useState<View>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let current = true;
    setView({ state: "loading" });
    api().query.list(query)
      .then((response) => { if (current) { setView({ state: "results", results: response.data }); } })
      .catch((cause: unknown) => { if (current) { setView({ state: "error", message: errorMessage(cause), unauthorized: isUnauthorized(cause) }); } });

    // A newer search (or leaving the page) supersedes this one.
    return () => { current = false; };
  }, [query, attempt]);

  useEffect(() => {
    document.title = query ? `"${query}" | Lighthouse` : "Lighthouse";
  }, [query]);

  let content: ReactNode;
  if (view.state === "loading") {
    content = <Loading />;
  } else if (view.state === "error" && view.unauthorized) {
    content = (
      <Message title="Sign in to search">
        <p className="text-sm leading-relaxed text-neutral-500">This Lighthouse instance is only available to signed-in accounts.</p>
        <Link href={signInHref()} className="mt-1 rounded-md bg-neutral-900 px-4 no-underline py-2 text-sm font-semibold text-white hover:brightness-125">Sign in</Link>
      </Message>
    );
  } else if (view.state === "error") {
    content = (
      <Message title="Something went wrong">
        <p className="text-sm leading-relaxed text-neutral-500">{view.message}</p>
        <button onClick={() => setAttempt(attempt + 1)} className="mt-1 rounded-md bg-neutral-900 px-4 py-2 text-sm font-semibold text-white shadow-none hover:brightness-125">Try again</button>
      </Message>
    );
  } else if (view.results.length === 0) {
    content = (
      <Message title="No results">
        <p className="text-sm leading-relaxed text-neutral-500">Try adjusting filters or changing your query.</p>
      </Message>
    );
  } else {
    content = (
      <div className="column row_gap_6">
        {/* <BlueskyPosts/> */}
        {view.results.map((result, index) => <SearchResult key={`${result.url}-${index}`} result={result} />)}
      </div>
    );
  }

  return (
    <QueryLayout>
      {content}
    </QueryLayout>
  );
}
