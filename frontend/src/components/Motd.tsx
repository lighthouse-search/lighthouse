"use client";

import BoilerPlate from "@/components/BoilerPlate";
import { useInstance } from "@/lib/instance";

/** The instance's message of the day (`[motd] content` in the server config), as a warning notice. Nothing when it has none. */
export default function Motd({ className }: { className?: string }) {
  const motd = useInstance()?.motd;
  if (!motd) return null;
  return <BoilerPlate variant="warning" className={className}>{motd}</BoilerPlate>;
}
