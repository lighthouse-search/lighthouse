import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useRouter } from "next/router";

interface SearchInputProps {
  autoFocus?: boolean;
  className?: string;
  onSearch?: (query: string) => void;
}

/** The search box. Enter goes to /query?q=…, staying on the page (shallow) when already there. */
export default function SearchInput({ autoFocus = false, className, onSearch }: SearchInputProps) {
  const router = useRouter();
  const input = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");

  // Follows ?q= so the box shows what's being searched, including after back/forward.
  useEffect(() => {
    const current = new URLSearchParams(window.location.search).get("q");
    setQuery(current ?? "");
  }, [router.asPath]);

  useEffect(() => {
    if (autoFocus) {
      input.current?.focus();
    }
  }, [autoFocus]);

  function onKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key !== "Enter") { return; }
    e.preventDefault();

    router.push({ pathname: "/query", query: { q: query } }, undefined, { shallow: router.pathname === "/query" });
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
