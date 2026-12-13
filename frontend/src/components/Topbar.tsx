"use client";

import { useEffect, useState, type CSSProperties } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import type { Account } from "@oracularhades/lighthouse";
import Logo from "@/components/Logo";
import ProfilePic from "@/components/ProfilePic";
import { api } from "@/lib/api";
import { isUnauthorized } from "@/lib/errors";
import { clearCredentials, isSignedIn, signInHref } from "@/lib/session";

/** The bar across the top of every page: the logo, and the account (or a sign-in link). */
export default function Topbar({ className, style }: { className?: string; style?: CSSProperties }) {
  const pathname = usePathname();
  // Resolved in an effect: credentials live in localStorage, and reading it while rendering breaks hydration.
  const [signedIn, setSignedIn] = useState<boolean | null>(null);
  const [account, setAccount] = useState<Account | null>(null);

  useEffect(() => {
    if (!isSignedIn()) {
      setSignedIn(false);
      return;
    }
    setSignedIn(true);

    api().account.me()
      .then((response) => setAccount(response.data))
      .catch((cause: unknown) => {
        // The server no longer accepts this device (signed out elsewhere, or the password was reset).
        if (isUnauthorized(cause)) {
          clearCredentials();
          setSignedIn(false);
        }
      });
  }, []);

  return (
    <div className={`box-border flex h-[45px] w-full flex-row items-center justify-between overflow-x-scroll p-2 pl-4 pr-4 ${className ?? ""}`} style={style}>
      <div className="flex flex-row items-center gap-x-2">
        {!pathname.startsWith("/search") && <Logo className="text-[18px] text-white" />}
      </div>

      <div className="flex flex-row items-center gap-x-2 [&_a]:text-base [&_a]:text-white [&_a]:underline">
        {signedIn === true && <ProfilePic href="/settings" loading={!account} account={account} />}
        {signedIn === false && <Link href={signInHref()}>Sign in</Link>}
      </div>
    </div>
  );
}
