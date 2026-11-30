import type { CSSProperties } from "react";
import Link from "next/link";
import type { Account } from "@oracularhades/lighthouse";
import LoadingSpinner from "@/components/LoadingSpinner";

interface ProfilePicProps {
  account?: Account | null;
  loading?: boolean;
  href?: string;
  style?: CSSProperties;
}

const PLACEHOLDER_COUNT = 6;

// Accounts don't have real pictures yet, so each gets one of the placeholders, picked from its id so it's the same
// everywhere it shows up.
function placeholderFor(id: string | undefined): string {
  let hash = 0;
  for (const character of id ?? "") {
    hash = (hash * 31 + character.charCodeAt(0)) >>> 0;
  }
  return `/profile-pictures/${hash % PLACEHOLDER_COUNT}.png`;
}

export default function ProfilePic({ account, loading = false, href, style }: ProfilePicProps) {
  const content = (
    <button style={style} className="profile_pic">
      {loading
        ? <LoadingSpinner size={15} />
        : <img src={placeholderFor(account?.id)} alt="Your profile picture." />}
    </button>
  );

  return href ? <Link href={href} className="no-underline">{content}</Link> : content;
}
