import type { Metadata } from "next";
import AppShell from "@/components/AppShell";

export const metadata: Metadata = { title: "Map" };

export default function Map() {
  return (
    <AppShell className="map_container">
      <iframe className="map_iframe" src="https://earth.nullschool.net/#current/wind/surface/level/orthographic=-186.08,-38.34,819" />
    </AppShell>
  );
}
