// Signing in and the settings that follow the user (docs/auth.md, "The web app").

import { useCallback, useEffect, useState } from "react";
import { APPEARANCE_KEY } from "./appearance";
import { OLD_SETTINGS_KEY, SETTINGS_KEY } from "./book-hooks";
import type { AuthStatus, DataClient, Me } from "./client";
import { save, sendTo, stored } from "./stored";

/** The stores kept on the server for each user. */
const STORES = [APPEARANCE_KEY, SETTINGS_KEY];
/** Whose copy of the stores this device holds: a user id. */
const OWNER_KEY = "earmark:user";

/** How long a change waits before it is sent. */
export const SEND_DELAY_MS = 500;

/** The sign-in page, coming back to `next` (a path) after. */
export const signInUrl = (next: string) =>
  next === "/" ? "/sign-in" : `/sign-in?next=${encodeURIComponent(next)}`;

/** A base to resolve this site's paths against. */
const here = "http://earmark.invalid";

/**
 * `next` from the sign-in page's URL if it is a path on this site, else the library. It is
 * resolved as the browser would (`/\evil.example` and `/\t/evil.example` are other sites),
 * and the path it resolves to mustn't be one either (`/.//evil.example` is `//evil.example`).
 */
export function safeNext(next: unknown) {
  if (typeof next !== "string" || !next.startsWith("/")) return "/";
  const url = new URL(next, here);
  const path = url.pathname + url.search + url.hash;
  return url.origin === here && !/^\/[/\\]/.test(path) ? path : "/";
}

/**
 * What `load` (a stable function: `useCallback`) answers, once it does; undefined until
 * then, or if it can't. `reload` asks again, after a change.
 */
export function useLoaded<T>(load: () => Promise<T>) {
  const [value, setValue] = useState<T>();
  const [asked, setAsked] = useState(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `asked` is how reload asks again.
  useEffect(() => {
    let live = true;
    load().then(
      (v) => live && setValue(v),
      (e) => console.warn("loading failed:", e),
    );
    return () => {
      live = false;
    };
  }, [load, asked]);
  const reload = useCallback(() => setAsked((n) => n + 1), []);
  return [value, reload] as const;
}

/** Who is signed in, once the server says; undefined until then, or if it can't. */
export function useAuth(client: DataClient): AuthStatus | undefined {
  return useLoaded(useCallback(() => client.auth(), [client]))[0];
}

/** A refusal's words for the screen: the server's message, when it gave one. */
export const errorMessage = (e: unknown) =>
  e instanceof Error ? e.message : String(e);

/**
 * Runs a change (`act`) and then `reload`s; `error`: the server's message when it was
 * refused, shown until the next change.
 */
export function useAct(reload: () => void) {
  const [error, setError] = useState<string>();
  const act = useCallback(
    async (change: () => Promise<unknown>) => {
      setError(undefined);
      try {
        await change();
        reload();
      } catch (e) {
        setError(errorMessage(e));
      }
    },
    [reload],
  );
  return [act, error] as const;
}

/** Unix seconds as the date and time, in the reader's own words; "—" for none. */
export const dateTime = (s: number | null | undefined) =>
  s ? new Date(s * 1000).toLocaleString() : "—";

/**
 * Whether the user may change the library and see Settings › Server: an admin, which with
 * sign-in off (AUTH_DISABLED) everyone is.
 */
export const isAdmin = (auth: AuthStatus | undefined) =>
  auth?.user?.role === "admin";

/**
 * Where the app goes instead of `pathname` (`href`: it with its search), if anywhere: the
 * setup page while the server is in setup, the sign-in page when signed out, on from those
 * pages once signed in (but for a sign-in the app started), and to Settings from Settings › Server and its pages for anyone
 * but an admin.
 */
export function redirect(
  auth: AuthStatus,
  pathname: string,
  href: string,
): string | undefined {
  const page = auth.user ? undefined : auth.setup ? "/setup" : "/sign-in";
  const onAccountPage = pathname === "/setup" || pathname === "/sign-in";
  if (!page) {
    if (/^\/settings\/server(\/|$)/.test(pathname) && !isAdmin(auth))
      return "/settings";
    // A sign-in the app started signs in the app, whoever this browser is signed in as.
    if (
      pathname === "/sign-in" &&
      new URL(href, here).searchParams.has("mobile")
    )
      return undefined;
    return onAccountPage ? "/" : undefined;
  }
  if (pathname === page) return undefined;
  if (page === "/setup")
    // From the sign-in page, its search comes along: why the provider's sign-in failed.
    return pathname === "/sign-in" ? page + href.slice(pathname.length) : page;
  return onAccountPage ? page : signInUrl(href);
}

/**
 * Takes the user's settings at sign-in or load: each store the server has replaces this
 * device's (every reader and the theme follow at once). One it lacks is sent from this
 * device, if the device's copy is this user's or from before accounts; else it is dropped,
 * so nobody inherits another's. From then on every change is sent.
 */
export function syncPreferences(client: DataClient, me: Me) {
  const owner = stored(OWNER_KEY);
  const mine = owner === null || owner === me.id;
  const send = (key: string, value: unknown) => {
    client
      .savePreference(key, value)
      .catch((e) => console.warn(`saving ${key} on the server failed:`, e));
  };
  // A change's send waits a moment for the next one: one request per burst (Aa's size
  // steps), and none overtaking a later one.
  const pending = new Map<string, ReturnType<typeof setTimeout>>();
  const later = (key: string, value: unknown) => {
    clearTimeout(pending.get(key));
    pending.set(
      key,
      setTimeout(() => send(key, value), SEND_DELAY_MS),
    );
  };
  for (const key of STORES) {
    const theirs = me.preferences[key];
    const local = stored(
      key,
      key === SETTINGS_KEY ? OLD_SETTINGS_KEY : undefined,
    );
    if (theirs && typeof theirs === "object") save(key, JSON.stringify(theirs));
    else if (!mine) save(key, null);
    else if (local) {
      save(key, local);
      try {
        send(key, JSON.parse(local));
      } catch {} // Hand-edited: kept here, read as the defaults, not sent.
    }
  }
  // Its value is under the new key now, or dropped.
  save(OLD_SETTINGS_KEY, null);
  save(OWNER_KEY, me.id);
  sendTo(later);
}

/** After sign-out: this device keeps nobody's settings. */
export function forgetPreferences() {
  sendTo(undefined);
  for (const key of [...STORES, OWNER_KEY]) save(key, null);
}
