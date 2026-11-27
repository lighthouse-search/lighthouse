import Head from "next/head";
import Link from "next/link";
import AppShell from "@/components/AppShell";
import Logo from "@/components/Logo";
import SearchInput from "@/components/SearchInput";

/** The home page: the logo and a search box over a photo. */
export default function Search() {
  return (
    <AppShell className="search_container text-white" fullBackground>
      <Head>
        <title>Lighthouse</title>
      </Head>
      <div className="search_bar_container flex flex-col items-center w-full gap-5 -mt-16">
        <Logo />
        <SearchInput autoFocus className="h-[45px]" />
      </div>

      <div className="image-attribution flex">
        <p>Photo by <Link href="https://unsplash.com/photos/gray-seal-rHmn-CYiMlo" className="underline" target="_blank">Shannon VanDenHeuvel</Link></p>
      </div>
    </AppShell>
  );
}
