"use client";

import { useEffect, useState } from "react";
import { mock_enabled, mock_forced, set_mock_enabled } from "@/lib/mock";

// Shown whenever the page is rendering fixtures instead of real API data, so
// mock mode can't be left on by accident. Renders nothing when it's off.
export default function MockBadge({ className }: { className?: string }) {
  // Resolved in an effect rather than during render: mock state lives in
  // localStorage, and reading it while rendering breaks hydration.
  const [enabled, setEnabled] = useState(false);
  const [forced, setForced] = useState(false);

  useEffect(() => {
    setEnabled(mock_enabled());
    setForced(mock_forced());
  }, []);

  if (!enabled) { return null; }

  function turnOff() {
    set_mock_enabled(false);
    window.location.reload();
  }

  return (
    <div className={`flex flex-wrap items-center gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200 ${className ?? ""}`}>
      <span className="font-bold uppercase tracking-wide">Mock data</span>
      <span className="text-amber-200/70">No server is being contacted. Try <code className="font-mono">mock:empty</code>, <code className="font-mono">mock:error</code>, <code className="font-mono">mock:slow</code> or <code className="font-mono">mock:many</code> in the search box.</span>
      {forced
        ? <span className="text-amber-200/70">(forced by NEXT_PUBLIC_mock_data)</span>
        : <button onClick={turnOff} className="ml-auto cursor-pointer rounded border border-amber-500/40 px-2 py-1 font-semibold hover:bg-amber-500/20">Turn off</button>}
    </div>
  );
}
