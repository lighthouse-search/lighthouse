"use client";

import { useEffect, useState } from "react";

// How long ago, Bluesky style: "now", "5m", "3h", "2d", "1mo", "2y".
function ago(date: Date, now: Date): string {
    const minutes = Math.floor((now.getTime() - date.getTime()) / 60000);
    if (minutes < 1) { return "now"; }
    if (minutes < 60) { return `${minutes}m`; }
    const hours = Math.floor(minutes / 60);
    if (hours < 24) { return `${hours}h`; }
    const days = Math.floor(hours / 24);
    if (days < 30) { return `${days}d`; }
    const months = Math.floor(days / 30);
    if (months < 12) { return `${months}mo`; }
    return `${Math.floor(days / 365)}y`;
}

// "14:05 30-10-2026", or "14:05 10-30-2026" for American visitors (browser locale in the US), in their time zone.
function full(date: Date): string {
    const pad = (n: number) => String(n).padStart(2, "0");
    let american = false;
    try {
        american = new Intl.Locale(navigator.language).maximize().region === "US";
    } catch {
        // An unparseable locale: day first.
    }
    const day = pad(date.getDate());
    const month = pad(date.getMonth() + 1);
    const calendar = american ? `${month}-${day}-${date.getFullYear()}` : `${day}-${month}-${date.getFullYear()}`;
    return `${pad(date.getHours())}:${pad(date.getMinutes())} ${calendar}`;
}

/** When a post was made: how long ago, with the full date and time in a tooltip. Both depend on the visitor's
 *  clock and locale, so they're filled in in the browser rather than when the page is built. */
export default function PostTime({ createdAt }: { createdAt: string }) {
    const [label, setLabel] = useState<{ ago: string; full: string } | null>(null);

    useEffect(() => {
        const date = new Date(createdAt);
        setLabel({ ago: ago(date, new Date()), full: full(date) });
    }, [createdAt]);

    return (
        <time dateTime={createdAt} title={label?.full} className="shrink-0 text-[13px] text-neutral-500 cursor-default">
            {label?.ago}
        </time>
    );
}
