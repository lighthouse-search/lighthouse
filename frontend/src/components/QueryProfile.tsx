"use client";

import { Fragment, type ReactNode } from "react";
import type { Profile, ProfileChild, ProfileFactLink, ProfileSpouse } from "@oracularhades/lighthouse";
import Link from "next/link";
import { useProfileImage } from "@/lib/profile-image";
import { QueryUrl } from "@/app/query/Query";

export function StatRow({ header, children }: { header: string; children: ReactNode }) {
    return (
        <p className="font_size_14"><b>{header}</b> {children}</p>
    )
}

// A search for someone the profile names, which shows their profile if they have one.
function PersonLink({ name }: { name: string }) {
    return <Link href={QueryUrl(name)}>{name}</Link>;
}

// "m. April 4, 2008 – 2015", as much of it as is known.
function married({ start, end }: ProfileSpouse): string | null {
    if (start && end) { return `m. ${start} – ${end}`; }
    if (start) { return `m. ${start}`; }
    if (end) { return `until ${end}`; }
    return null;
}

// One row of people (or groups), each linked, with a note after them: "Spouses Susan Buffett (m. 1952 – 2004) • Astrid Menks".
function PeopleRow<T extends { name: string }>({ header, people, note }: { header: string; people: T[]; note: (person: T) => string | null }) {
    return (
        <StatRow header={header}>
            {people.map((person, index) => (
                <Fragment key={`${person.name}-${index}`}>
                    {index > 0 && " • "}
                    <PersonLink name={person.name} />
                    {note(person) && ` (${note(person)})`}
                </Fragment>
            ))}
        </StatRow>
    );
}

// Spouses, children, then parents, under Born and Died.
function Family({ profile }: { profile: Profile }) {
    // A server from before spouses, children and parents doesn't send them.
    const spouses = profile.spouses ?? [];
    const children = profile.children ?? [];
    const parents = profile.parents ?? [];
    return (
        <>
            {spouses.length > 0 && (
                <PeopleRow header={spouses.length > 1 ? "Spouses" : "Spouse"} people={spouses} note={married} />
            )}
            {children.length > 0 && (
                <PeopleRow header="Children" people={children} note={(child: ProfileChild) => child.age} />
            )}
            {parents.length > 0 && (
                <PeopleRow header="Parents" people={parents} note={() => null} />
            )}
        </>
    );
}

/** The Wikipedia article a search names (from /query/profile), beside the results. */
export default function QueryProfile({ profile }: { profile: Profile }) {
    const image = useProfileImage(profile.image);
    // Their family goes under when they were born and died (kept together), or at the end without either.
    const familyAfter = ["Died", "Born"].find((label) => profile.facts.some((fact) => fact.label === label));

    return (
        // As wide beside the results whether or not it has a paragraph to fill it; full width above them on smaller screens.
        <div className="flex w-full max-w-[660px] flex-col gap-y-[4px] lg:w-[400px] lg:shrink-0">
            <div className="column gap-y-[6px] p-[10px] overflow-hidden rounded-lg border border-(--surface-subtle-border)">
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

                    {profile.facts.map((fact) => (
                        <Fragment key={fact.label}>
                            {/* A server from before linked facts doesn't send links. */}
                            {fact.links?.length
                                ? <PeopleRow header={fact.label} people={fact.links} note={(link: ProfileFactLink) => link.note} />
                                : <StatRow header={fact.label}>{fact.value}</StatRow>}
                            {fact.label === familyAfter && <Family profile={profile} />}
                        </Fragment>
                    ))}
                    {!familyAfter && <Family profile={profile} />}
                </div>
            </div>
            <p className="text-[11px] text-neutral-500">Powered by Wikimedia. <Link href="https://donate.wikimedia.org/w/index.php" className="text-neutral-500 underline">Donate.</Link></p>
        </div>
    )
}
