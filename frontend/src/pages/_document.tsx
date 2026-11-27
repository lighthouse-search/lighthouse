import { Head, Html, Main, NextScript } from "next/document";

export default function Document() {
  return (
    <Html lang="en">
      <Head>
        <link rel="icon" href="/favicon.ico" />
        {/* Lets browsers offer Lighthouse as a search engine (served by the API: /opensearch.xml). */}
        <link rel="search" type="application/opensearchdescription+xml" href="/opensearch.xml" title="Lighthouse" />
      </Head>
      <body>
        <Main />
        <NextScript />
      </body>
    </Html>
  );
}
