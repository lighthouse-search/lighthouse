"use client";

import ScrollRow from "@/components/ScrollRow";
import BlueskyPost from "./BlueskyPost";

export default function BlueskyPosts() {
    return (
        // Header tight to its posts, and space after the section, so the two read as one block apart from the results.
        <section className="flex flex-col gap-y-2 pb-4">
            <h2 className="text-[18px] font-semibold leading-tight text-neutral-900">Posts from Bluesky</h2>
            <ScrollRow className="gap-x-4">
                <BlueskyPost/>
                {/* <BlueskyPost/>
                <BlueskyPost/>
                <BlueskyPost/>
                <BlueskyPost/>
                <BlueskyPost/> */}
            </ScrollRow>
        </section>
    )
}
