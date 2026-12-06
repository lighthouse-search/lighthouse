"use client";

import { useEffect, useRef, useState, type ReactNode } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { faChevronLeft, faChevronRight } from "@fortawesome/free-solid-svg-icons";

// Touch screens swipe instead. On small screens the arrows sit inside the row's edges, as half outside them they'd be
// past the page's side padding (off the screen, and scrolling the page sideways).
const arrowClass = "absolute top-1/2 -translate-y-1/2 z-10 flex h-9 w-9 items-center justify-center rounded-full border border-neutral-300 bg-white text-neutral-700 shadow-md hover:bg-neutral-100 pointer-coarse:hidden";

/** A row that scrolls sideways, with arrows to page through it, snapping to its items (give each `snap-start`). */
export default function ScrollRow({ className = "", children }: { className?: string; children: ReactNode }) {
    const row = useRef<HTMLDivElement>(null);
    const [canScroll, setCanScroll] = useState({ left: false, right: false });

    // Which arrows to show: none when everything fits, and not one pointing past either end.
    const update = () => {
        const el = row.current;
        if (!el) { return; }
        setCanScroll({ left: el.scrollLeft > 0, right: el.scrollLeft + el.clientWidth < el.scrollWidth - 1 });
    };

    useEffect(() => {
        update();
        const el = row.current;
        if (!el) { return; }
        const observer = new ResizeObserver(update);
        observer.observe(el);
        return () => observer.disconnect();
    }, []);

    // Most of a screenful at a time, so the last item stays in view for context; the row's scroll snapping then
    // settles on the nearest item, as it does after a partial scroll by hand.
    const scroll = (direction: 1 | -1) => {
        const el = row.current;
        el?.scrollBy({ left: direction * el.clientWidth * 0.8, behavior: "smooth" });
    };

    return (
        <div className="relative">
            <div ref={row} onScroll={update} className={`flex overflow-x-auto snap-x snap-mandatory [scrollbar-width:none] [&::-webkit-scrollbar]:hidden ${className}`}>
                {children}
            </div>
            {canScroll.left && (
                <button type="button" onClick={() => scroll(-1)} aria-label="Scroll left" className={`${arrowClass} left-1 sm:left-0 sm:-translate-x-1/2`}>
                    <FontAwesomeIcon icon={faChevronLeft} />
                </button>
            )}
            {canScroll.right && (
                <button type="button" onClick={() => scroll(1)} aria-label="Scroll right" className={`${arrowClass} right-1 sm:right-0 sm:translate-x-1/2`}>
                    <FontAwesomeIcon icon={faChevronRight} />
                </button>
            )}
        </div>
    );
}
