import Head from "next/head";
import AppShell from "@/components/AppShell";

export default function Map() {
  return (
    <AppShell className="map_container">
      <Head>
        <title>Map</title>
      </Head>
      <iframe className="map_iframe" src="https://earth.nullschool.net/#current/wind/surface/level/orthographic=-186.08,-38.34,819" />
    </AppShell>
  );
}
