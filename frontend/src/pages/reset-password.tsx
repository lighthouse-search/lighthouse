import { useState } from "react";
import Head from "next/head";
import Link from "next/link";
import AuthForm, { AuthField } from "@/components/AuthForm";
import { api } from "@/lib/api";

/** Where the emailed reset link lands: /reset-password?token=… */
export default function ResetPassword() {
  const [password, setPassword] = useState("");
  const [done, setDone] = useState(false);

  async function submit() {
    const token = new URLSearchParams(window.location.search).get("token");
    if (!token) {
      throw new Error("This reset link is missing its token. Request a new one.");
    }
    await api().auth.password_reset(token, password);
    setDone(true);
  }

  return (
    <>
      <Head>
        <title>Set a new password | Lighthouse</title>
      </Head>
      {done
        ? (
          <AuthForm title="Password set" submitLabel="Sign in" onSubmit={async () => { window.location.href = "/signin"; }}>
            <p role="status" className="text-sm text-neutral-700">Your password has been changed and every device has been signed out. Sign in with your new password.</p>
          </AuthForm>
        )
        : (
          <AuthForm title="Set a new password" submitLabel="Set password" onSubmit={submit} footer={<Link href="/forgot-password">Request a new link</Link>}>
            <AuthField label="New password" type="password" autoComplete="new-password" minLength={8} value={password} onChange={(e) => setPassword(e.target.value)} />
          </AuthForm>
        )}
    </>
  );
}
