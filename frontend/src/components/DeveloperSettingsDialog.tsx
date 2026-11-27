"use client";

import { useEffect, useState } from "react";
import Dialog from "@/components/Dialog";
import LabelledInput from "@/components/LabelledInput";
import { CUSTOM_API_STORAGE_KEY, DIALOG_ID, openDeveloperSettings } from "@/lib/developer-settings";
import { mock_enabled, mock_forced, set_mock_enabled } from "@/lib/mock";

export default function DeveloperSettingsDialog() {
  const [endpoint, setEndpoint] = useState("");
  const [mock, setMock] = useState(false);
  const [mockLocked, setMockLocked] = useState(false);

  useEffect(() => {
    setEndpoint(localStorage.getItem(CUSTOM_API_STORAGE_KEY) || "");
    setMock(mock_enabled());
    setMockLocked(mock_forced());

    // Cmd/Ctrl+Shift+E opens developer settings from any screen, so the
    // endpoint stays changeable even when a page fails to load its data.
    function onKeyDown(e: KeyboardEvent) {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === "e") {
        e.preventDefault();
        openDeveloperSettings();
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  function toggleMock(enabled: boolean) {
    setMock(enabled);
    set_mock_enabled(enabled);
    // Reload so mounted pages refetch — against fixtures, or against the API again.
    window.location.reload();
  }

  function save() {
    const value = endpoint.trim();
    try {
      if (value === "") {
        localStorage.removeItem(CUSTOM_API_STORAGE_KEY);
      } else {
        // Accept an origin ("http://localhost:4459") or a full base, and
        // store the normalized API base the library expects.
        localStorage.setItem(CUSTOM_API_STORAGE_KEY, new URL("/api/native-v1", value).href);
      }
    } catch (e) {
      alert(`Invalid URL: ${(e as Error).message}`);
      return;
    }
    // Reload so already-mounted components refetch against the new endpoint.
    window.location.reload();
  }

  function reset() {
    localStorage.removeItem(CUSTOM_API_STORAGE_KEY);
    setEndpoint("");
    window.location.reload();
  }

  return (
    <Dialog id={DIALOG_ID} header="Developer settings" className="developer_settings_dialog">
      <div className="column row_gap_8">
        <LabelledInput header="Custom API endpoint" placeholder="e.g. http://localhost:4459" value={endpoint} onChange={(e) => setEndpoint(e.target.value)} />
        <p className="greyText font_size_12 developer_settings_dialog_hint">Overrides the API origin this site talks to. Leave blank to use this site's origin. (Open anytime with Cmd/Ctrl+Shift+E.)</p>
        <div className="row column_gap_8 developer_settings_dialog_actions">
          <button className="developer_settings_dialog_save" onClick={save}>Save &amp; reload</button>
          <button className="developer_settings_dialog_reset" onClick={reset}>Reset</button>
        </div>

        <div className="flex flex-col gap-1 border-t border-white/10 pt-3">
          <label className="flex cursor-pointer items-center gap-2 text-sm">
            <input type="checkbox" checked={mock} disabled={mockLocked} onChange={(e) => toggleMock(e.target.checked)} />
            Use mock data (no server needed)
          </label>
          <p className="text-xs leading-relaxed text-neutral-500">
            Serves fixtures instead of calling the API, so search results, settings and signing in work without a dev server.
            Search for <code className="font-mono">mock:empty</code>, <code className="font-mono">mock:error</code>, <code className="font-mono">mock:slow</code> or <code className="font-mono">mock:many</code> to exercise those states.
            {mockLocked && " Forced on by NEXT_PUBLIC_mock_data, so it can't be turned off here."}
          </p>
        </div>
      </div>
    </Dialog>
  );
}
