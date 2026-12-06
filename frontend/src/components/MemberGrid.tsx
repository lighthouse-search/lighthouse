"use client";

import type { ProfileMember } from "@oracularhades/lighthouse";
import Link from "next/link";
import { QueryUrl } from "@/app/query/Query";
import ScrollRow from "@/components/ScrollRow";
import { useProfileImage } from "@/lib/profile-image";

// "2010 - 2015", "2010 -" while they're still in it (as far as Wikidata says), or nothing without a start.
function years({ start, end }: ProfileMember): string | null {
    if (start && end) { return `${start} - ${end}`; }
    // if (start) { return `${start} -`; }
    if (end) { return `until ${end}`; }
    return null;
}

export function MemberGridItem({ member }: { member: ProfileMember }) {
    const image = useProfileImage(member.image);
    return (
        <Link href={QueryUrl(member.name)} className="shrink-0 snap-start rounded-sm text-inherit no-underline transition-colors hover:bg-neutral-100 hover:border-neutral-400 active:bg-neutral-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-neutral-500">
            <div className="flex flex-col gap-y-[2px] w-[110px] p-[5px]">
                {/* The same size while it loads, or without an image. */}
                {image
                    ? <img src={image} alt={member.name} className="w-25 h-25 object-cover rounded-sm border border-(--surface-subtle-border)"/>
                    : <div className="w-25 h-25 rounded-sm border border-(--surface-subtle-border) bg-(--surface-subtle)"/>}
                <div className="flex flex-col">
                    <p className="font-bold truncate">{member.name}</p>
                    <p className="text-[14px] truncate">{years(member)}</p>
                </div>
            </div>
        </Link>
    )
}

/** A group's members (from its profile), above the results. */
export default function MemberGrid({ members }: { members: ProfileMember[] }) {
    return (
        <div className="flex flex-col gap-y-1 pb-4">
            <h1 className="font-bold text-[18px]">Members</h1>
            {/* Pulled left by the items' padding, so the first image lines up with the header. Below lg (where it's the
              page's full width) it runs on to the screen's edge, so a member cut off there shows there are more. */}
            <ScrollRow className="gap-x-[5px] -ml-[5px] -mr-3.5 pr-3.5 lg:mr-0 lg:pr-0">
                {members.map((member) => <MemberGridItem key={member.id} member={member} />)}
            </ScrollRow>
        </div>
    )
}
