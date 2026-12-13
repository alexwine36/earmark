// Settings › Appearance (docs/ux.md, "Design push decisions"): kept on this device.
import type { Tint } from "@repo/bindings";
import type { CSSProperties } from "react";
import { type Checks, oneOf, useStored } from "./stored";

export type { Tint };

export type Appearance = {
  theme: "dark" | "light" | "system";
  /** "Tint from cover". */
  tint: boolean;
  /** The library grid: 3 per row, 2 per row, or rows. */
  librarySize: "compact" | "large" | "list";
};

export const APPEARANCE_KEY = "earmark:appearance";

const defaults = (): Appearance => ({
  theme: "system",
  tint: true,
  librarySize: "compact",
});

const checks: Checks<Appearance> = {
  theme: oneOf("dark", "light", "system"),
  librarySize: oneOf("compact", "large", "list"),
};

/**
 * Sets `.dark` on <html> from the stored theme now, when the system theme changes and on a
 * `key` event (whose detail is the saved text, which storage may have refused); returns the
 * cleanup. Self-contained, because `themeScript` inlines it.
 */
export function watchTheme(key: string) {
  const system = matchMedia("(prefers-color-scheme: dark)");
  let saved: string | undefined;
  const apply = (e?: Event) => {
    if (e instanceof CustomEvent) saved = e.detail;
    let theme: unknown;
    try {
      theme = JSON.parse(saved ?? localStorage.getItem(key) ?? "{}").theme;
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

/** The appearance settings; a theme change applies at once (a save fires watchTheme's event). */
export function useAppearance() {
  return useStored(APPEARANCE_KEY, defaults, undefined, checks);
}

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
