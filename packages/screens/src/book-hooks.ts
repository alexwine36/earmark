// The book screen's ties to the browser: settings in localStorage, and saving the position
// on page hide. Mobile swaps these for its own storage and app lifecycle.
import type { Mode } from "@repo/bindings";
import { useCallback, useEffect, useRef, useState } from "react";
import type { DataClient, Position } from "./client";

export type Settings = {
  page: "day" | "sepia" | "dusk" | "night";
  fontSize: number;
  layout: "paged" | "scroll";
  /** "Keep playing while I read": follow-along instead of pausing. */
  follow: boolean;
};

export const SETTINGS_KEY = "earmark:reader";
/** The key from before the project was called Earmark, read until the first save. */
const OLD_SETTINGS_KEY = "read-sync:reader";

/** Narrow screens; wide ones get 21 px text. */
export const DEFAULT_SETTINGS: Settings = {
  page: "dusk",
  fontSize: 19,
  layout: "paged",
  follow: false,
};

function load(): Settings {
  const wide = globalThis.matchMedia?.("(min-width: 768px)").matches;
  const defaults = { ...DEFAULT_SETTINGS, fontSize: wide ? 21 : 19 };
  try {
    return {
      ...defaults,
      ...JSON.parse(
        localStorage.getItem(SETTINGS_KEY) ??
          localStorage.getItem(OLD_SETTINGS_KEY) ??
          "{}",
      ),
    };
  } catch {
    return defaults;
  }
}

/** The reader's settings, kept across visits. */
export function useSettings() {
  const [settings, setSettings] = useState(load);
  const update = useCallback((s: Partial<Settings>) => {
    setSettings((old) => {
      const next = { ...old, ...s };
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(next));
      return next;
    });
  }, []);
  return [settings, update] as const;
}

/**
 * Saves `current()`: 2 s after `key` last changed, at once on a mode switch (not on open),
 * on page hide and on leaving the book.
 */
export function usePositionSaver(
  client: DataClient,
  bookId: string,
  current: () => Position | null,
  key: string,
  mode: Mode,
) {
  const latest = useRef(current);
  latest.current = current;
  const save = useCallback(() => {
    const p = latest.current();
    if (!p) return;
    client
      .savePosition(bookId, p)
      .catch((e: unknown) => console.warn("couldn't save the position", e));
  }, [client, bookId]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: key is the debounce trigger
  useEffect(() => {
    const t = setTimeout(save, 2000);
    return () => clearTimeout(t);
  }, [key, save]);

  const opened = useRef(mode);
  useEffect(() => {
    if (mode === opened.current) return;
    opened.current = mode;
    save();
  }, [mode, save]);

  useEffect(() => {
    const hide = () => document.visibilityState === "hidden" && save();
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("pagehide", save);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("pagehide", save);
      save();
    };
  }, [save]);
}
