import type { Metadata } from "next";
import SignUp from "./SignUp";

export const metadata: Metadata = { title: "Create an account | Lighthouse" };

export default function Page() {
  return <SignUp />;
}
