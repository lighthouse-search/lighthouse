import type { AppProps } from "next/app";
import Head from "next/head";
import { Roboto } from "next/font/google";
import DeveloperSettingsDialog from "@/components/DeveloperSettingsDialog";

// Every stylesheet in this app is global (plain CSS, not CSS Modules), and the
// Pages Router only permits global CSS to be imported from here. Keeping them
// in one list also makes the cascade order explicit, instead of depending on
// which component happened to be imported first.
import "@/styles/global.css";

import "@/components/AppShell.css";
import "@/components/DeveloperSettingsDialog.css";
import "@/components/Dialog.css";
import "@/components/IconButton.css";
import "@/components/LabelledInput.css";
import "@/components/Loading.css";
import "@/components/LoadingSpinner.css";
import "@/components/Logo.css";
import "@/components/Panel.css";
import "@/components/ProfilePic.css";
import "@/components/SearchInput.css";
import "@/components/SearchResult.css";
import "@/components/SettingRow.css";
import "@/components/Topbar.css";

import "@/pages/map.css";
import "@/pages/query.css";
import "@/pages/search.css";

const roboto = Roboto({
  subsets: ["latin"],
  weight: ["400", "700"],
});

export default function App({ Component, pageProps }: AppProps) {
  return (
    // display:contents applies the font to the whole page without introducing a
    // layout box, so the page shell still measures against the viewport.
    <div className={roboto.className} style={{ display: "contents" }}>
      <Head>
        {/* Default title; pages replace it. */}
        <title>Lighthouse</title>
        <meta name="viewport" content="width=device-width, initial-scale=1" />
      </Head>
      <Component {...pageProps} />

      {/* Mounted globally so it's reachable on any screen, including
          when a page fails to load (e.g. a wrong/unset API endpoint). */}
      <DeveloperSettingsDialog />
    </div>
  );
}
