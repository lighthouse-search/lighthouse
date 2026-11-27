import type { Metadata } from "next";
import ForgotPassword from "./ForgotPassword";

export const metadata: Metadata = { title: "Reset your password | Lighthouse" };

export default function Page() {
  return <ForgotPassword />;
}
