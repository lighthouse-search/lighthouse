"use client";

import { useEffect, useRef, useState } from "react";
import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { faChevronLeft, faChevronRight } from "@fortawesome/free-solid-svg-icons";
import BlueskyPost from "./BlueskyPost";

const arrowClass = "absolute top-1/2 -translate-y-1/2 z-10 flex h-9 w-9 items-center justify-center rounded-full border border-neutral-300 bg-white text-neutral-700 shadow-md hover:bg-neutral-100";

export default function BlueskyPosts() {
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

    // Most of a screenful at a time, so the last card stays in view for context; the row's scroll snapping then
    // settles on the nearest card, as it does after a partial scroll by hand.
    const scroll = (direction: 1 | -1) => {
        const el = row.current;
        el?.scrollBy({ left: direction * el.clientWidth * 0.8, behavior: "smooth" });
    };

    return (
        // Header tight to its posts, and space after the section, so the two read as one block apart from the results.
        <section className="flex flex-col gap-y-2 pb-4">
            <h2 className="text-[18px] font-semibold leading-tight text-neutral-900">Posts from Bluesky</h2>
            <div className="relative">
                <div ref={row} onScroll={update} className="flex gap-x-4 overflow-x-auto snap-x snap-mandatory [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
                    <BlueskyPost/>
                    {/* <BlueskyPost/>
                    <BlueskyPost/>
                    <BlueskyPost/>
                    <BlueskyPost/>
                    <BlueskyPost/> */}
                </div>
                {canScroll.left && (
                    <button type="button" onClick={() => scroll(-1)} aria-label="Scroll left" className={`${arrowClass} left-0 -translate-x-1/2`}>
                        <FontAwesomeIcon icon={faChevronLeft} />
                    </button>
                )}
                {canScroll.right && (
                    <button type="button" onClick={() => scroll(1)} aria-label="Scroll right" className={`${arrowClass} right-0 translate-x-1/2`}>
                        <FontAwesomeIcon icon={faChevronRight} />
                    </button>
                )}
            </div>
        </section>
    )
}
