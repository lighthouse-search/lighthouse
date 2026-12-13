"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";

export type BoilerPlateVariant = "plain" | "info" | "warning" | "error";

// Solid, light panels rather than tints, so the text reads the same over the search photo and on a white page.
const variantClasses: Record<BoilerPlateVariant, string> = {
  plain: "",
  info: "rounded-lg border border-sky-300 bg-sky-50 px-4 py-3 text-sky-900",
  warning: "rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-amber-900",
  error: "rounded-lg border border-red-300 bg-red-50 px-4 py-3 text-red-900",
};

/**
 * A block of plain notice text. Lines starting with "- " become a bulleted list; other lines become paragraphs.
 * `variant` colours it as a notice; "plain" (the default) leaves it uncoloured. It's at most 285px tall: longer
 * text scrolls inside it, with a "Scroll for more" tip until the end is reached.
 *
 * Pass the text as a template literal (`<BoilerPlate>{`...`}</BoilerPlate>`): plain JSX text joins its lines
 * together, which would lose the line breaks the lists are found by.
 */
export default function BoilerPlate({ children, variant = "plain", className }: {
  children: string;
  variant?: BoilerPlateVariant;
  className?: string;
}) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [moreBelow, setMoreBelow] = useState(false);

  // Re-checked on scroll and whenever the box or its text changes size (e.g. the window narrows and the text wraps).
  useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;

    // 1px of slack: scroll positions can be fractional, so the bottom may never quite equal scrollHeight.
    const update = () => setMoreBelow(element.scrollTop + element.clientHeight < element.scrollHeight - 1);
    update();

    element.addEventListener("scroll", update, { passive: true });
    const observer = new ResizeObserver(update);
    observer.observe(element);
    for (const child of element.children) observer.observe(child);
    return () => {
      element.removeEventListener("scroll", update);
      observer.disconnect();
    };
  }, [children]);

  const blocks: ReactNode[] = [];
  let items: string[] = [];

  // Ends the list being collected, if there is one.
  const closeList = () => {
    if (items.length === 0) return;
    blocks.push(
      <ul key={blocks.length} className="list-disc pl-5">
        {items.map((item, index) => <li key={index}>{item}</li>)}
      </ul>
    );
    items = [];
  };

  for (const line of children.split("\n").map((line) => line.trim())) {
    if (line.startsWith("- ")) {
      items.push(line.slice(2));
    } else {
      closeList();
      if (line) blocks.push(<p key={blocks.length}>{line}</p>);
    }
  }
  closeList();

  return (
    // No width of its own: the caller sizes it (via className) to line up with what's around it.
    <div className={`flex max-h-[285px] flex-col gap-1 text-sm ${variantClasses[variant]} ${className ?? ""}`}>
      <div ref={scrollRef} className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto">
        {blocks}
      </div>
      {moreBelow && <p aria-hidden className="shrink-0 text-center text-xs opacity-70">Scroll for more ↓</p>}
    </div>
  );
}
