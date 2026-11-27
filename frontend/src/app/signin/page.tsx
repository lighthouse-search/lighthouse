import type { Metadata } from "next";
import SignIn from "./SignIn";

export const metadata: Metadata = { title: "Sign in | Lighthouse" };

export default function Page() {
  return <SignIn />;
}
