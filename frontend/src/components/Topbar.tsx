"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import type { Account } from "@oracularhades/lighthouse";
import Logo from "@/components/Logo";
import ProfilePic from "@/components/ProfilePic";
import { api } from "@/lib/api";
import { isUnauthorized } from "@/lib/errors";
import { clearCredentials, isSignedIn, signInHref } from "@/lib/session";

/** The bar across the top of every page: the logo, and the account (or a sign-in link). */
export default function Topbar({ className }: { className?: string }) {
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
    <div className={`topbar ${className ?? ""}`}>
      <div className="left">
        {!pathname.startsWith("/search") && <Logo />}
      </div>

      <div className="right">
        {signedIn === true && <ProfilePic href="/settings" loading={!account} account={account} />}
        {signedIn === false && <Link href={signInHref()}>Sign in</Link>}
      </div>
    </div>
  );
}
