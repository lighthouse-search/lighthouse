"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import AuthForm, { AuthField } from "@/components/AuthForm";
import { api } from "@/lib/api";
import { redirectTarget, signIn } from "@/lib/session";

export default function SignIn() {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [allowSignup, setAllowSignup] = useState(false);
  const [signupHref, setSignupHref] = useState("/signup");

  useEffect(() => {
    // Signups are open unless the server says otherwise (its default too), so an unreachable /instance still offers the link.
    api().instance.get().then((instance) => setAllowSignup(instance.allow_signup)).catch(() => setAllowSignup(true));
    setSignupHref(`/signup${window.location.search}`);
  }, []);

  async function submit() {
    await signIn(email, password);
    window.location.href = redirectTarget();
  }

  return (
    <AuthForm
      title="Sign in"
      submitLabel="Sign in"
      onSubmit={submit}
      footer={<>
        <Link href="/forgot-password">Forgot password?</Link>
        {allowSignup && <p>New here? <Link href={signupHref}>Create an account</Link></p>}
      </>}
    >
      <AuthField label="Email" type="email" autoComplete="email" value={email} onChange={(e) => setEmail(e.target.value)} />
      <AuthField label="Password" type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} />
    </AuthForm>
  );
}
