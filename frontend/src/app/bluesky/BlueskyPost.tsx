import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { faComment, faHeart } from "@fortawesome/free-regular-svg-icons";
import { faRetweet } from "@fortawesome/free-solid-svg-icons";
import PostTime from "./PostTime";

// Placeholders until posts come from the API.
const createdAt = "2026-11-30T14:05:00Z";
const postUrl = "https://bsky.app/profile/threddyrex.org/post/3mynunexsvs2k";
const profilePic = "https://cdn.bsky.app/img/avatar/plain/did:plc:wtdzzfgzjpirnk5wvpjutqoy/bafkreiahoixmvuo7blc5dhmul5w64llaeofxfu6qmsu7zewe5jvum2ntdy";
const name = "Josh";
const domain = "oracularhades.com";
const content = "this post mentions example.com";
const images: any[] = [
];

// A post's images (Bluesky allows up to 4), laid out like Bluesky does: one wide, two side by side, three as a tall
// one beside two stacked, four in a 2x2 grid. Each is cropped to fill its cell.
function PostImages({ images }: { images: string[] }) {
    const shown = images.slice(0, 4);
    if (shown.length === 0) { return null; }
    const layout = {
        1: "grid-cols-1 aspect-[4/3]",
        2: "grid-cols-2 aspect-[2/1]",
        3: "grid-cols-2 grid-rows-2 aspect-[4/3]",
        4: "grid-cols-2 grid-rows-2 aspect-[4/3]",
    }[shown.length];
    return (
        <div className={`grid gap-1 overflow-hidden rounded-[6px] ${layout}`}>
            {shown.map((src, index) => (
                <img
                    key={src}
                    src={src}
                    alt=""
                    className={`h-full w-full min-h-0 object-cover ${shown.length === 3 && index === 0 ? "row-span-2" : ""}`}
                />
            ))}
        </div>
    );
}

export default function BlueskyPost() {
    return (
        // The whole card links to the post, and reacts to hover and press like a button.
        <a
            href={postUrl}
            className="flex flex-col gap-y-2 w-[280px] shrink-0 snap-start p-4 rounded-[8px] border border-neutral-300 text-inherit no-underline transition-colors hover:bg-neutral-100 hover:border-neutral-400 active:bg-neutral-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-neutral-500"
        >
            <div className="flex items-center gap-x-2">
                <img className="w-[40px] h-[40px] rounded-full" src={profilePic}/>
                <div className="flex justify-between gap-x-2 w-full min-w-0">
                    <div className="flex flex-col min-w-0">
                        <p className="text-[15px] font-semibold leading-tight truncate">{name}</p>
                        <p className="text-[13px] text-neutral-500 leading-tight truncate">@{domain}</p>
                    </div>
                    <PostTime createdAt={createdAt} />
                </div>
            </div>
            <p className="text-[14px] leading-[1.4] whitespace-pre-line break-words line-clamp-10">{content}</p>
            <PostImages images={images} />
            <div className="mt-auto flex text-[13px] text-neutral-500 gap-x-4">
                <span className="flex items-center gap-x-1.5"><FontAwesomeIcon icon={faHeart} aria-label="Likes" />0</span>
                <span className="flex items-center gap-x-1.5"><FontAwesomeIcon icon={faComment} aria-label="Replies" />0</span>
                <span className="flex items-center gap-x-1.5"><FontAwesomeIcon icon={faRetweet} aria-label="Reposts" />0</span>
            </div>
        </a>
    )
}
