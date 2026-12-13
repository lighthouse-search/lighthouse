// The instance's settings (GET /instance), fetched once per page load and shared by everything that shows them:
// the background photo, its credit and the message of the day.

import { useEffect, useState, type CSSProperties } from "react";
import type { Instance } from "@oracularhades/lighthouse";
import { api } from "@/lib/api";

let request: Promise<Instance | null> | null = null;

/** The instance's settings, or null if they couldn't be fetched (callers fall back to defaults). */
export function getInstance(): Promise<Instance | null> {
  request ??= api().instance.get().catch(() => null);
  return request;
}

/** The instance's settings once they've loaded; null until then, or if they couldn't be fetched. */
export function useInstance(): Instance | null {
  const [instance, setInstance] = useState<Instance | null>(null);
  useEffect(() => {
    let current = true;
    getInstance().then((result) => { if (current) setInstance(result); });
    return () => { current = false; };
  }, []);
  return instance;
}

/**
 * The `style` that puts the configured photo (`[image] image`) behind an element with the `photo_background` class.
 * Inline because the URL is only known at runtime. Undefined without one, leaving photo_background's dark fill.
 */
export function usePhotoBackground(): CSSProperties | undefined {
  const url = useInstance()?.image?.image;
  // JSON.stringify quotes and escapes the URL, which is also a valid CSS string.
  return url ? { backgroundImage: `url(${JSON.stringify(url)})` } : undefined;
}
