import type { Metadata } from "next";
import ResetPassword from "./ResetPassword";

export const metadata: Metadata = { title: "Set a new password | Lighthouse" };

export default function Page() {
  return <ResetPassword />;
}
