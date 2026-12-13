"use client";

import Link from "next/link";
import { useInstance } from "@/lib/instance";

/** "Photo by …" for the background photo (`[image] credit_name`/`credit_link` in the server config). Nothing without a name. */
export default function PhotoCredit({ className }: { className?: string }) {
  const image = useInstance()?.image;
  if (!image?.credit_name) return null;

  return (
    <div className={className}>
      <p>
        Photo by{" "}
        {image.credit_link
          ? <Link href={image.credit_link} className="underline" target="_blank">{image.credit_name}</Link>
          : image.credit_name}
      </p>
    </div>
  );
}
