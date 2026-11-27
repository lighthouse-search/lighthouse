import { useEffect, useState } from "react";
import Head from "next/head";
import Link from "next/link";
import AuthForm, { AuthField } from "@/components/AuthForm";
import { redirectTarget, signUp } from "@/lib/session";

export default function SignUp() {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [signinHref, setSigninHref] = useState("/signin");

  useEffect(() => {
    setSigninHref(`/signin${window.location.search}`);
  }, []);

  async function submit() {
    await signUp(email, password, name);
    window.location.href = redirectTarget();
  }

  return (
    <>
      <Head>
        <title>Create an account | Lighthouse</title>
      </Head>
      <AuthForm
        title="Create an account"
        submitLabel="Create account"
        onSubmit={submit}
        footer={<p>Already have an account? <Link href={signinHref}>Sign in</Link></p>}
      >
        <AuthField label="Name" autoComplete="name" required={false} value={name} onChange={(e) => setName(e.target.value)} />
        <AuthField label="Email" type="email" autoComplete="email" value={email} onChange={(e) => setEmail(e.target.value)} />
        <AuthField label="Password" type="password" autoComplete="new-password" minLength={8} value={password} onChange={(e) => setPassword(e.target.value)} />
      </AuthForm>
    </>
  );
}
