"use client";

import { Suspense, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useRouter, useSearchParams } from "next/navigation";

interface SearchInputProps {
  autoFocus?: boolean;
  className?: string;
  onSearch?: (query: string) => void;
}

/** The search box. Enter goes to /query?q=…, staying on the page when already there. */
export default function SearchInput(props: SearchInputProps) {
  // Reading ?q= opts out of prerendering up to the nearest Suspense boundary; keep that boundary around just the box
  // so the rest of the page still prerenders.
  return (
    <Suspense fallback={<input className={`search_bar_input ${props.className ?? ""}`} placeholder="Search" />}>
      <SearchBox {...props} />
    </Suspense>
  );
}

function SearchBox({ autoFocus = false, className, onSearch }: SearchInputProps) {
  const router = useRouter();
  const searchParams = useSearchParams();
  const input = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");

  // Follows ?q= so the box shows what's being searched, including after back/forward.
  useEffect(() => {
    setQuery(searchParams.get("q") ?? "");
  }, [searchParams]);

  useEffect(() => {
    if (autoFocus) {
      input.current?.focus();
    }
  }, [autoFocus]);

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key !== "Enter") { return; }
    e.preventDefault();

    router.push(`/query/?${new URLSearchParams({ q: query })}`);
    onSearch?.(query);
  }

  return (
    <input
      ref={input}
      className={`search_bar_input ${className ?? ""}`}
      placeholder="Search"
      value={query}
      onChange={(e) => setQuery(e.target.value)}
      onKeyDown={onKeyDown}
    />
  );
}
