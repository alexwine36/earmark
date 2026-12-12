// Settings › Appearance (docs/ux.md, "Design push decisions"): kept on this device.
import type { CSSProperties } from "react";
import { useEffect } from "react";
import { useStored } from "./stored";

export type Appearance = {
  theme: "dark" | "light" | "system";
  /** "Tint from cover". */
  tint: boolean;
  /** The library grid: 3 per row, 2 per row, or rows. */
  librarySize: "compact" | "large" | "list";
};

export const APPEARANCE_KEY = "earmark:appearance";

export const DEFAULT_APPEARANCE: Appearance = {
  theme: "system",
  tint: true,
  librarySize: "compact",
};

/**
 * Sets `.dark` on <html> from the stored theme now, when the system theme changes and on a
 * `key` event; returns the cleanup. Self-contained, because `themeScript` inlines it.
 */
export function watchTheme(key: string) {
  const system = matchMedia("(prefers-color-scheme: dark)");
  const apply = () => {
    let theme: unknown;
    try {
      theme = JSON.parse(localStorage.getItem(key) ?? "{}").theme;
    } catch {}
    document.documentElement.classList.toggle(
      "dark",
      theme === "dark" || (theme !== "light" && system.matches),
    );
  };
  apply();
  system.addEventListener("change", apply);
  addEventListener(key, apply);
  return () => {
    system.removeEventListener("change", apply);
    removeEventListener(key, apply);
  };
}

/** For a <script> in the page head, so the theme is right before the first paint. */
export const themeScript = `(${watchTheme})(${JSON.stringify(APPEARANCE_KEY)})`;

/** The appearance settings; a theme change applies at once. */
export function useAppearance() {
  const [appearance, update] = useStored(APPEARANCE_KEY, DEFAULT_APPEARANCE);
  // After the commit, so the new theme is already stored when watchTheme reads it.
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when the stored theme changes
  useEffect(() => {
    dispatchEvent(new Event(APPEARANCE_KEY));
  }, [appearance.theme]);
  return [appearance, update] as const;
}

// shortcut: typed here from the tint contract until B adds `tint` to LibraryBook / BookDetail
// in @repo/bindings; then import it from there.
/** The cover's dominant colour in OKLCH: hue in degrees, chroma 0–0.4. */
export type Tint = { hue: number; chroma: number };

/**
 * The style for a container with class `tint`: the cover's hue, or none (the neutral
 * fallback) for no cover, a near-grey cover, or "Tint from cover" off.
 */
export function tintStyle(
  tint: Tint | null | undefined,
  on: boolean,
): CSSProperties | undefined {
  if (!on || !tint || tint.chroma < 0.02) return undefined;
  return { "--tint-h": tint.hue, "--tint-c": 1 } as CSSProperties;
}

/** `tintStyle` with the user's "Tint from cover" setting. */
export function useTint(tint: Tint | null | undefined) {
  return tintStyle(tint, useAppearance()[0].tint);
}
