import Link from "next/link";

export default function Logo() {
  return (
    <Link href="/search" className="logo_div no_a no-underline">
      <h1 className="logo_title hover_underline">Lighthouse</h1>
    </Link>
  );
}
