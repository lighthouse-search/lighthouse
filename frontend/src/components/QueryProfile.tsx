"use client";

import { useEffect, useState, type ReactNode } from "react";
import type { Profile } from "@oracularhades/lighthouse";
import Link from "next/link";
import { api } from "@/lib/api";

export function StatRow({ header, children }: { header: string; children: ReactNode }) {
    return (
        <p className="font_size_14"><b>{header}</b> {children}</p>
    )
}

// An object URL for the profile's image, loaded through the server's Wikimedia proxy (the browser never contacts
// Wikimedia). Null until it's loaded, or if it can't be.
function useProfileImage(url: string | null): string | null {
    const [src, setSrc] = useState<string | null>(null);

    useEffect(() => {
        setSrc(null);
        if (!url) { return; }

        let current = true;
        let objectUrl: string | null = null;
        api().query.profile_image(url)
            .then((blob) => {
                if (!current) { return; }
                objectUrl = URL.createObjectURL(blob);
                setSrc(objectUrl);
            })
            .catch(() => {});

        return () => {
            current = false;
            if (objectUrl) { URL.revokeObjectURL(objectUrl); }
        };
    }, [url]);

    return src;
}

/** The Wikipedia article a search names (from /query/profile), beside the results. */
export default function QueryProfile({ profile }: { profile: Profile }) {
    const image = useProfileImage(profile.image);

    return (
        <div className="flex flex-col gap-y-[4px]">
            <div className="column gap-y-[6px] p-[10px] max-w-[660px] lg:max-w-[400px] overflow-hidden rounded-lg border border-(--surface-subtle-border)">
                {image && (
                    <div className="row align_items_unset column_gap_4 scrollX [&_img]:block [&_img]:max-h-[200px] [&_img]:w-auto [&_img]:object-contain">
                        <img src={image} alt={profile.title}/>
                    </div>
                )}

                <div className="column gap-y-[6px]">
                    <div className="column gap-y-[2px]">
                        <h2 className="font-bold text-[22px]">{profile.title}</h2>
                        {profile.extract && (
                            <p className="description font_size_14">{profile.extract} <span className="whitespace-nowrap">-- <a href={profile.url}>Wikipedia</a></span></p>
                        )}
                    </div>

                    {profile.facts.map((fact) => <StatRow key={fact.label} header={fact.label}>{fact.value}</StatRow>)}
                </div>
            </div>
            <p className="text-[11px] text-neutral-500">Powered by Wikimedia. <Link href="https://donate.wikimedia.org/w/index.php" className="text-neutral-500 underline">Donate.</Link></p>
        </div>
    )
}
