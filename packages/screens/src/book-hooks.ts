// The book screen's ties to the browser: settings in localStorage, and saving the position
// on page hide. Mobile swaps these for its own storage and app lifecycle.
import type { Mode } from "@repo/bindings";
import { useCallback, useEffect, useRef } from "react";
import type { DataClient, Position } from "./client";
import { useStored } from "./stored";

export type Settings = {
  page: "day" | "sepia" | "dusk" | "night";
  /** Set by a pick in Aa; until then the page follows the app theme (see `pageColor`). */
  pagePicked: boolean;
  fontSize: number;
  layout: "paged" | "scroll";
  /** "Keep playing while I read": follow-along instead of pausing. */
  follow: boolean;
};

export const SETTINGS_KEY = "earmark:reader";
/** The key from before the project was called Earmark, read until the first save. */
export const OLD_SETTINGS_KEY = "read-sync:reader";

/** Narrow screens; wide ones get 21 px text. */
export const DEFAULT_SETTINGS: Settings = {
  page: "dusk",
  pagePicked: false,
  fontSize: 19,
  layout: "paged",
  follow: false,
};

const defaults = () => ({
  ...DEFAULT_SETTINGS,
  fontSize: globalThis.matchMedia?.("(min-width: 768px)").matches ? 21 : 19,
});

/**
 * The page colour to show: the reader's pick, else "theme" (Day in light, Dusk in dark; see
 * globals.css). A Dusk saved before `pagePicked` existed is the old default, stored along
 * with another setting, so it counts as no pick.
 */
export const pageColor = (s: Settings) =>
  s.pagePicked || s.page !== "dusk" ? s.page : "theme";

/** The reader's settings, kept across visits. */
export function useSettings() {
  return useStored(SETTINGS_KEY, defaults, OLD_SETTINGS_KEY);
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
