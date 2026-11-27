import type { Metadata } from "next";
import Query from "./Query";

export const metadata: Metadata = { title: "Lighthouse" };

export default function Page() {
  return <Query />;
}
