import { useEffect, useState } from "react";
import Head from "next/head";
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
    api().instance.get().then((instance) => setAllowSignup(instance.allow_signup)).catch(() => {});
    setSignupHref(`/signup${window.location.search}`);
  }, []);

  async function submit() {
    await signIn(email, password);
    window.location.href = redirectTarget();
  }

  return (
    <>
      <Head>
        <title>Sign in | Lighthouse</title>
      </Head>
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
    </>
  );
}
