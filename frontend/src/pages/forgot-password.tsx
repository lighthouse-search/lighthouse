import { useState } from "react";
import Head from "next/head";
import Link from "next/link";
import AuthForm, { AuthField } from "@/components/AuthForm";
import { api } from "@/lib/api";

/** Emails a reset link. Also how accounts from before Lighthouse had passwords set their first one. */
export default function ForgotPassword() {
  const [email, setEmail] = useState("");
  const [sent, setSent] = useState(false);

  async function submit() {
    await api().auth.password_reset_request(email);
    setSent(true);
  }

  return (
    <>
      <Head>
        <title>Reset your password | Lighthouse</title>
      </Head>
      <AuthForm
        title="Reset your password"
        submitLabel={sent ? "Send again" : "Send reset link"}
        onSubmit={submit}
        footer={<Link href="/signin">Back to sign in</Link>}
      >
        {sent
          ? <p role="status" className="text-sm text-neutral-700">If there's an account for {email}, we've emailed it a link to set a new password. It expires in an hour.</p>
          : <p className="text-sm text-neutral-600">Enter your account's email and we'll send you a link to set a new password.</p>}
        <AuthField label="Email" type="email" autoComplete="email" value={email} onChange={(e) => setEmail(e.target.value)} />
      </AuthForm>
    </>
  );
}
