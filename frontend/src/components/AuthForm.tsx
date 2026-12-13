"use client";

import { useState, type FormEvent, type InputHTMLAttributes, type ReactNode } from "react";
import Logo from "@/components/Logo";
import { errorMessage } from "@/lib/errors";
import { usePhotoBackground } from "@/lib/instance";

interface AuthFormProps {
  title: string;
  submitLabel: string;
  /** Runs on submit. Throw to show the error above the button. */
  onSubmit: () => Promise<void>;
  children: ReactNode;
  /** Links under the form, e.g. "Forgot password?". */
  footer?: ReactNode;
}

/** The centred card the sign-in, sign-up and password reset pages share. */
export default function AuthForm({ title, submitLabel, onSubmit, children, footer }: AuthFormProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const photoBackground = usePhotoBackground();

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await onSubmit();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    // body is overflow: hidden (styles/global.css), so this scrolls itself on short screens.
    <div className="photo_background h-screen overflow-y-auto" style={photoBackground}>
      <div className="flex min-h-full flex-col items-center justify-center gap-6 px-4 py-8">
      <Logo className="text-4xl text-white" />
      <form onSubmit={submit} className="flex w-full max-w-[380px] flex-col gap-3 rounded-xl bg-white p-6 shadow-2xl">
        <h2 className="text-xl font-bold text-neutral-900">{title}</h2>
        {children}
        {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
        <button
          type="submit"
          disabled={busy}
          className="mt-1 rounded-md bg-neutral-900 px-4 py-2.5 text-sm font-semibold text-white shadow-none hover:brightness-125 disabled:opacity-60"
        >
          {busy ? "Please wait…" : submitLabel}
        </button>
        {footer && <div className="flex flex-col gap-1 text-sm text-neutral-600 [&_a]:underline">{footer}</div>}
      </form>
      </div>
    </div>
  );
}

interface AuthFieldProps extends InputHTMLAttributes<HTMLInputElement> {
  label: string;
}

/** A labelled input for AuthForm. */
export function AuthField({ label, ...props }: AuthFieldProps) {
  return (
    <label className="flex flex-col gap-1 text-sm text-neutral-700">
      {label}
      <input {...props} required={props.required ?? true} className="h-auto w-full rounded-md !bg-neutral-100 px-3 py-2.5 text-base text-neutral-900" />
    </label>
  );
}
