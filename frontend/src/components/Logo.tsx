import Link from "next/link";

/** The "Lighthouse" wordmark, linking home. `className` styles the title (its size and color). */
export default function Logo({ className }: { className?: string }) {
  return (
    <Link href="/search" className="flex flex-row items-center justify-center no-underline">
      <h1 className={`[font-family:system-ui] font-bold no-underline hover:underline [text-shadow:-0.1px_-0.1px_0_black,0.1px_-0.1px_0_black,-0.1px_0.1px_0_black,0.1px_0.1px_0_black] ${className ?? ""}`}>
        Lighthouse
      </h1>
    </Link>
  );
}
