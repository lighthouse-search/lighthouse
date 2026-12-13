"use client";

import { Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import Link from "next/link";
import { useSearchParams } from "next/navigation";
import type { Profile, SearchResult as Result } from "@oracularhades/lighthouse";
import AppShell from "@/components/AppShell";
import Loading from "@/components/Loading";
import MockBadge from "@/components/MockBadge";
import SearchInput from "@/components/SearchInput";
import SearchResult from "@/components/SearchResult";
import { api } from "@/lib/api";
import { errorMessage, isUnauthorized } from "@/lib/errors";
import { signInHref } from "@/lib/session";
import QueryProfile from "@/components/QueryProfile";
import MemberGrid from "@/components/MemberGrid";
import Pagination from "@/components/Pagination";
// Unused while <BlueskyPosts/> below is commented out (an unused import fails `next build`).
// import BlueskyPosts from "../bluesky/BlueskyPosts";

// Results load this many at a time; "Show more results" (Pagination) gets the next lot.
const PAGE_SIZE = 15;

interface QueryLayoutProps {
  view: View;
  profile?: Profile | null;
  onRetry?: () => void;
  more?: More;
  onShowMore?: () => void;
}

function QueryLayout({ view, profile, onRetry, more, onShowMore }: QueryLayoutProps) {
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
        <button onClick={() => onRetry?.()} className="mt-1 rounded-md bg-neutral-900 px-4 py-2 text-sm font-semibold text-white shadow-none hover:brightness-125">Try again</button>
      </Message>
    );
  } else {
    content = (
      <div className="column row_gap_6">
        {/* <BlueskyPosts/> */}
        {view.results.map((result, index) => <SearchResult key={`${result.url}-${index}`} result={result} />)}
        {view.results.length === 0 && <NoResults />}
      </div>
    );
  }

  return (
    <AppShell className="flex flex-col min-h-full shrink-0 w-full gap-y-1 px-3.5 pt-1 pb-3.5 gap-x-2.5 md:pl-12">
      {/* The page (AppShell) scrolls, not this. */}
        <MockBadge />

        <div className="max-w-[660px] sticky top-0 z-10 bg-white pt-2.5 pb-2 after:pointer-events-none after:absolute after:inset-x-0 after:content-['']"> {/* after:top-full after:h-3 after:bg-linear-to-b after:from-white after:to-transparent */}
          <div className="flex w-full items-center gap-x-2">
            <SearchInput className="h-11 flex-1 !rounded-lg border border-(--surface-subtle-border) bg-(--surface-subtle) !pl-4 !pr-12 !py-0 !text-[15px] shadow-[0_1px_2px_rgba(0,0,0,0.08)] transition-[border-color,box-shadow] duration-150 ease-[ease] placeholder:text-[#9aa0a6] focus:border-(--surface-subtle-border-hover) focus:shadow-[0_1px_4px_rgba(0,0,0,0.14)]" />
            {/* <IconButton icon="/icons/filter1.svg" aria-label="Filters" /> */}
          </div>
        </div>

        {/* <div className="flex-col w-full min-w-0 p-0.5 max-w-[680px] row_gap_6"> */}
          {/* Stays at the top of the page's scroll area (just under the topbar) while the results scroll under it,
            covering them with the page background and fading out below so they don't end at a hard line. */}

        {/* Smaller screens stack the profile above the results (it comes after them, for wide screens' right column). */}
        <div className="flex flex-col-reverse gap-y-4 lg:flex-row lg:gap-x-8 pb-3.5">
          <div className="flex flex-col w-full min-w-0 max-w-[660px] gap-y-4">
            {/* A server from before members doesn't send them. */}
            <div className="flex flex-col w-full min-w-0">
              {profile?.members?.length ? <MemberGrid members={profile.members} /> : null}
              {content}
            </div>
            {view.state === "results" && view.results.length < view.total && (
              <Pagination onShowMore={() => onShowMore?.()} loading={more?.loading ?? false} error={more?.error ?? null} />
            )}
          </div>
          {profile && <QueryProfile profile={profile} />}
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
  | { state: "results"; results: Result[]; total: number }
  | { state: "error"; message: string; unauthorized: boolean };

// Loading the next page of results.
type More = { loading: boolean; error: string | null };

/** Search results for ?q=. */
export default function Query() {
  // ?q= is only known in the browser (this is a static export), so the results render client-side; the
  // fallback keeps the page shell in the prerendered HTML.
  return (
    <Suspense fallback={<QueryLayout view={{ state: "loading" }} />}>
      <QueryResults />
    </Suspense>
  );
}

function QueryResults() {
  const query = useSearchParams().get("q") ?? "";
  const [view, setView] = useState<View>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const [profile, setProfile] = useState<Profile | null>(null);
  const [more, setMore] = useState<More>({ loading: false, error: null });
  // Which search the results on screen are for, so a page that arrives after a new search has started is dropped.
  const search = useRef(0);

  useEffect(() => {
    let current = true;
    search.current++;
    setView({ state: "loading" });
    setMore({ loading: false, error: null });
    api().query.list(query, undefined, { size: PAGE_SIZE })
      .then((response) => { if (current) { setView({ state: "results", results: response.data, total: response.stats.total }); } })
      .catch((cause: unknown) => { if (current) { setView({ state: "error", message: errorMessage(cause), unauthorized: isUnauthorized(cause) }); } });

    // A newer search (or leaving the page) supersedes this one.
    return () => { current = false; };
  }, [query, attempt]);

  // Asked for alongside the results rather than with them, so they don't wait on the server's Wikipedia lookup. A
  // search without one (or a failed lookup) just has no profile.
  useEffect(() => {
    let current = true;
    setProfile(null);
    if (query.trim()) {
      api().query.profile(query)
        .then((response) => { if (current) { setProfile(response.data); } })
        .catch(() => {});
    }
    return () => { current = false; };
  }, [query]);

  useEffect(() => {
    document.title = query ? `"${query}" | Lighthouse` : "Lighthouse";
  }, [query]);

  function showMore() {
    if (view.state !== "results" || more.loading) { return; }
    const forSearch = search.current;
    setMore({ loading: true, error: null });
    api().query.list(query, undefined, { from: view.results.length, size: PAGE_SIZE })
      .then((response) => {
        if (search.current !== forSearch) { return; }
        setView((view) => view.state === "results" ? {
          state: "results",
          results: [...view.results, ...response.data],
          // An empty page means there's no more, whatever the total said (OpenSearch stops at 10,000).
          total: response.data.length ? response.stats.total : view.results.length,
        } : view);
        setMore({ loading: false, error: null });
      })
      .catch((cause: unknown) => { if (search.current === forSearch) { setMore({ loading: false, error: errorMessage(cause) }); } });
  }

  return <QueryLayout view={view} profile={profile} onRetry={() => setAttempt(attempt + 1)} more={more} onShowMore={showMore} />;
}

function NoResults() {
  return (
    <Message title="No results">
      <p className="text-sm leading-relaxed text-neutral-500">Try adjusting filters or changing your query.</p>
    </Message>
  )
}

export function QueryUrl(query: string, page?: number) {
  const params = new URLSearchParams();
  params.set("q", query);
  if (page != null) {
    params.set("page", page.toString());
  }
  return `/query?${params.toString()}`;
}