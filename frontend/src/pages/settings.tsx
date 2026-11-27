import { useEffect, useState, type FormEvent } from "react";
import Head from "next/head";
import Link from "next/link";
import { useRouter } from "next/router";
import type { Account } from "@oracularhades/lighthouse";
import AppShell from "@/components/AppShell";
import LabelledInput from "@/components/LabelledInput";
import Loading from "@/components/Loading";
import Panel from "@/components/Panel";
import ProfilePic from "@/components/ProfilePic";
import SettingRow from "@/components/SettingRow";
import { api } from "@/lib/api";
import { openDeveloperSettings } from "@/lib/developer-settings";
import { errorMessage, isUnauthorized } from "@/lib/errors";
import { clearCredentials, isSignedIn, signInHref, signOut } from "@/lib/session";

function ChangePassword() {
  const [currentPassword, setCurrentPassword] = useState("");
  const [newPassword, setNewPassword] = useState("");
  const [status, setStatus] = useState<{ ok: boolean; message: string } | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    setBusy(true);
    setStatus(null);
    try {
      await api().auth.password_update(currentPassword, newPassword);
      setCurrentPassword("");
      setNewPassword("");
      setStatus({ ok: true, message: "Password changed. Your other devices have been signed out." });
    } catch (cause) {
      setStatus({ ok: false, message: errorMessage(cause) });
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-2">
      <LabelledInput header="Current password" type="password" autoComplete="current-password" required value={currentPassword} onChange={(e) => setCurrentPassword(e.target.value)} />
      <LabelledInput header="New password" type="password" autoComplete="new-password" required minLength={8} value={newPassword} onChange={(e) => setNewPassword(e.target.value)} />
      {status && <p role="status" className={`text-sm ${status.ok ? "text-green-700" : "text-red-600"}`}>{status.message}</p>}
      <button type="submit" disabled={busy} className="self-start disabled:opacity-60">{busy ? "Changing…" : "Change password"}</button>
    </form>
  );
}

export default function Settings() {
  const router = useRouter();
  const [account, setAccount] = useState<Account | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isSignedIn()) {
      router.replace(signInHref());
      return;
    }

    api().account.me()
      .then((response) => setAccount(response.data))
      .catch((cause: unknown) => {
        if (isUnauthorized(cause)) {
          clearCredentials();
          router.replace(signInHref());
          return;
        }
        setError(errorMessage(cause));
      });
  }, [router]);

  async function onSignOut() {
    await signOut();
    window.location.href = "/search";
  }

  if (account == null) {
    return (
      <AppShell className="query_search_container">
        <Head>
          <title>Settings</title>
        </Head>
        <div className="flex max-w-[600px] flex-col gap-2">
          {error ? <p className="text-sm text-red-600">{error}</p> : <Loading />}
          {/* Keep developer settings reachable even when the API is
              unreachable, so a bad endpoint can be corrected. */}
          <button onClick={openDeveloperSettings}>Developer settings</button>
        </div>
      </AppShell>
    );
  }

  return (
    <AppShell className="padding_16">
      <Head>
        <title>Settings</title>
      </Head>
      <div className="flex max-w-[600px] flex-col gap-2">
        <div className="row column_gap_10">
          <ProfilePic account={account} style={{ width: 60, height: 60 }} />
          <div className="column">
            <h2>{account.name}</h2>
            <p className="greyText">{account.email}</p>
          </div>
        </div>

        <Panel header="Account" className="column row_gap_8">
          <LabelledInput header="Name" placeholder="e.g. John Doe" defaultValue={account.name ?? ""} />
          <LabelledInput header="Email">
            <p>{account.email}</p>
          </LabelledInput>
          <button onClick={onSignOut} className="self-start">Sign out</button>
        </Panel>

        <Panel header="Change password" description="Signs out your other devices." className="column row_gap_8">
          <ChangePassword />
        </Panel>

        <Panel header="Search" className="column row_gap_8">
          <SettingRow header="Lighthouse Safe Search" description="This server supports searching content across AT-Protocol enabled websites (e.g. Bluesky). When enabled, ATProto accounts and posts will have enhanced embeds in search results.">
            <select>
              <option>Yes</option>
              <option>No</option>
            </select>
          </SettingRow>

          <SettingRow header="Include AI generated answers" description="This server supports LLM (AI) generated results from ChatGPT, Bing, Claude, HuggingFace or other LLMs.">
            <select>
              <option>Yes</option>
              <option>Ask</option>
              <option>No</option>
            </select>
          </SettingRow>

          <SettingRow header="Include AT-Protocol (Bluesky) results" description="This server supports searching content across AT-Protocol enabled websites (e.g. Bluesky). When enabled, ATProto accounts and posts will have enhanced embeds in search results.">
            <select>
              <option>Yes</option>
              <option>No</option>
            </select>
          </SettingRow>
        </Panel>

        <Panel header="Privacy" className="column row_gap_8">
          <SettingRow header="Location-based results" description="When enabled, IP-Address geolocation data will be used to return relevant results for your location.">
            <select>
              <option>Yes</option>
              <option>Ask</option>
              <option value="not_saved">No</option>
            </select>
          </SettingRow>
        </Panel>

        <Panel header="Developer" className="column row_gap_8">
          <button onClick={openDeveloperSettings} className="self-start">Developer settings</button>
        </Panel>

        <div className="column">
          <p className="greyText font_size_12">This server is powered by <Link href="https://example.com">Lighthouse</Link>. Made in Aotearoa New Zealand.</p>
          <div className="greyText font_size_12 row column_gap_4">
            This server is not operated or affiliated with the Lighthouse project. Server:
            <div className="row column_gap_8">
              <Link href="/terms">Terms of service</Link>
              <Link href="/privacy">Privacy policy</Link>
            </div>
          </div>
        </div>
      </div>
    </AppShell>
  );
}
