import type { ReactNode } from "react";
import type { Metadata } from "next";
import { Roboto } from "next/font/google";
import DeveloperSettingsDialog from "@/components/DeveloperSettingsDialog";

// Every stylesheet in this app is global (plain CSS, not CSS Modules). Keeping
// them in one list makes the cascade order explicit, instead of depending on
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

import "@/app/map/map.css";
import "@/app/query/query.css";
import "@/app/search/search.css";

const roboto = Roboto({
  subsets: ["latin"],
  weight: ["400", "700"],
});

export const metadata: Metadata = {
  // Default title; pages replace it.
  title: "Lighthouse",
  icons: { icon: "/favicon.ico" },
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <head>
        {/* Lets browsers offer Lighthouse as a search engine (served by the API: /opensearch.xml). */}
        <link rel="search" type="application/opensearchdescription+xml" href="/opensearch.xml" title="Lighthouse" />
      </head>
      <body className={roboto.className}>
        {children}

        {/* Mounted globally so it's reachable on any screen, including
            when a page fails to load (e.g. a wrong/unset API endpoint). */}
        <DeveloperSettingsDialog />
      </body>
    </html>
  );
}
