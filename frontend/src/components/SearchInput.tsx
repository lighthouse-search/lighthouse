"use client";

import { Suspense, useEffect, useRef, useState, type FormEvent } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { faPaperPlane } from "@fortawesome/free-solid-svg-icons";

interface SearchInputProps {
  autoFocus?: boolean;
  className?: string;
  onSearch?: (query: string) => void;
}

/** The search box. Enter (or its search button) goes to /query?q=…, staying on the page when already there. */
export default function SearchInput(props: SearchInputProps) {
  // Reading ?q= opts out of prerendering up to the nearest Suspense boundary; keep that boundary around just the box
  // so the rest of the page still prerenders.
  return (
    <Suspense fallback={<form role="search" className="search_bar relative flex w-full items-center"><input className={`search_bar_input ${props.className ?? ""}`} placeholder="Search" /><SearchButton /></form>}>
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

  function onSubmit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();

    router.push(`/query/?${new URLSearchParams({ q: query })}`);
    onSearch?.(query);
  }

  return (
    <form role="search" className="search_bar relative flex w-full items-center" onSubmit={onSubmit}>
      <input
        ref={input}
        className={`search_bar_input ${className ?? ""}`}
        placeholder="Search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      <SearchButton />
    </form>
  );
}

// Inside the right end of the box, which leaves room for it (SearchInput.css).
function SearchButton() {
  return (
    <button type="submit" aria-label="Search" className="absolute right-1.5 top-1/2 flex size-8 -translate-y-1/2 items-center justify-center rounded-md bg-neutral-200/70 p-0 text-neutral-600 shadow-none hover:bg-neutral-300/70 hover:text-neutral-800">
      <FontAwesomeIcon icon={faPaperPlane} />
    </button>
  );
}
