import type { Metadata } from "next";
import AppShell from "@/components/AppShell";
import Logo from "@/components/Logo";
import Motd from "@/components/Motd";
import PhotoCredit from "@/components/PhotoCredit";
import SearchInput from "@/components/SearchInput";

export const metadata: Metadata = { title: "Lighthouse" };

/** The home page: the logo and a search box over a photo. */
export default function Search() {
  return (
    <AppShell className="search_container text-white" fullBackground>
      <div className="search_bar_container flex flex-col items-center w-full gap-5 -mt-16">
        <Logo className="text-[48px] tracking-[-0.5px] text-white" />
        <SearchInput autoFocus className="h-[45px]" />
        {/* Sized like the search bar (search.css) so the two line up. */}
        <Motd className="w-[640px] max-w-[90%]" />
      </div>

      <PhotoCredit className="image-attribution flex" />
    </AppShell>
  );
}
