import { beforeEach, expect, test } from "bun:test";
import {
  forgetPreferences,
  redirect,
  SEND_DELAY_MS,
  safeNext,
  syncPreferences,
} from "./account";
import { APPEARANCE_KEY } from "./appearance";
import { SETTINGS_KEY } from "./book-hooks";
import type { AuthStatus, DataClient, Me } from "./client";
import { mockClient } from "./mock-client";
import { change } from "./stored";

const store = new Map<string, string>();
globalThis.localStorage = {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
} as Storage;

let sent: [string, unknown][] = [];
const client: DataClient = {
  ...mockClient(),
  savePreference: async (key, value) => void sent.push([key, value]),
};
const me = (id: string, preferences: Me["preferences"] = {}): Me => ({
  id,
  username: "ada",
  role: "admin",
  oidcLinked: false,
  preferences,
});

beforeEach(() => {
  store.clear();
  sent = [];
  forgetPreferences();
});

test("the root route sends the signed-out to sign in, and back after", () => {
  const out: AuthStatus = { setup: false, disabled: false };
  expect(redirect(out, "/books/7", "/books/7?mode=listen")).toBe(
    "/sign-in?next=%2Fbooks%2F7%3Fmode%3Dlisten",
  );
  expect(redirect(out, "/", "/")).toBe("/sign-in");
  expect(redirect(out, "/sign-in", "/sign-in?next=%2F")).toBeUndefined();
  expect(redirect(out, "/setup", "/setup")).toBe("/sign-in");
  // In setup, only the setup page.
  const setup = { ...out, setup: true };
  expect(redirect(setup, "/books/7", "/books/7")).toBe("/setup");
  expect(redirect(setup, "/sign-in", "/sign-in")).toBe("/setup");
  // A failed provider sign-in shows its message on the setup page.
  expect(redirect(setup, "/sign-in", "/sign-in?error=oidc_no_account")).toBe(
    "/setup?error=oidc_no_account",
  );
  expect(redirect(setup, "/setup", "/setup")).toBeUndefined();
  // Signed in (or sign-in off): on, and away from the account pages.
  const signedIn = { ...out, user: me("1") };
  expect(redirect(signedIn, "/books/7", "/books/7")).toBeUndefined();
  expect(redirect(signedIn, "/sign-in", "/sign-in")).toBe("/");
  // A sign-in the app started shows the form to a signed-in browser too.
  expect(redirect(signedIn, "/sign-in", "/sign-in?mobile=abc")).toBeUndefined();
  expect(redirect({ ...signedIn, setup: true }, "/", "/")).toBeUndefined();
  // Settings › Server is an admin's, as everyone is with sign-in off.
  const server = "/settings/server";
  expect(redirect(signedIn, server, server)).toBeUndefined();
  const reader = { ...signedIn, user: { ...me("2"), role: "user" as const } };
  expect(redirect(reader, server, server)).toBe("/settings");
  expect(redirect(reader, `${server}/`, `${server}/`)).toBe("/settings");
  expect(
    redirect({ ...signedIn, disabled: true }, server, server),
  ).toBeUndefined();
  const library = `${server}/library`;
  expect(redirect(reader, library, `${library}?review`)).toBe("/settings");
  expect(redirect(signedIn, library, library)).toBeUndefined();
  expect(redirect(reader, `${server}less`, `${server}less`)).toBeUndefined();
});

test("sign-in returns only to a path on this site", () => {
  expect(safeNext("/books/7?mode=listen")).toBe("/books/7?mode=listen");
  for (const next of [
    "https://evil.example",
    "//evil.example",
    "/\\evil.example",
    "/\t/evil.example",
    // Resolved paths that start with // are other sites when assigned.
    "/.//evil.example",
    "/..//evil.example",
    "/a/..//evil.example",
    "/%2e//evil.example",
    "/./\\evil.example",
    undefined,
    7,
  ])
    expect(safeNext(next)).toBe("/");
});

test("the server's settings replace this device's at sign-in", () => {
  store.set(APPEARANCE_KEY, '{"theme":"light"}');
  let heard: unknown;
  addEventListener(APPEARANCE_KEY, (e) => {
    heard = (e as CustomEvent).detail;
  });
  syncPreferences(client, me("1", { [APPEARANCE_KEY]: { theme: "dark" } }));
  expect(store.get(APPEARANCE_KEY)).toBe('{"theme":"dark"}');
  expect(heard).toBe('{"theme":"dark"}');
  expect(sent).toEqual([]);
});

test("after the upgrade, a store the server lacks is sent from the device", () => {
  store.set(APPEARANCE_KEY, '{"theme":"light"}');
  // From before the rename: moved to the new key, and sent.
  store.set("read-sync:reader", '{"fontSize":23}');
  syncPreferences(client, me("1"));
  expect(sent).toEqual([
    [APPEARANCE_KEY, { theme: "light" }],
    [SETTINGS_KEY, { fontSize: 23 }],
  ]);
  expect(store.get(SETTINGS_KEY)).toBe('{"fontSize":23}');
  expect(store.has("read-sync:reader")).toBe(false);
  expect(store.get("earmark:user")).toBe("1");
});

test("another user's copy on this device is dropped, not sent", () => {
  store.set("earmark:user", "2");
  store.set(APPEARANCE_KEY, '{"theme":"light"}');
  syncPreferences(client, me("1"));
  expect(sent).toEqual([]);
  expect(store.has(APPEARANCE_KEY)).toBe(false);
});

test("a change is sent once signed in, and not after sign-out", async () => {
  change(APPEARANCE_KEY, { theme: "dark" });
  expect(sent).toEqual([]);
  syncPreferences(client, me("1", { [APPEARANCE_KEY]: {} }));
  // A burst of changes is one send, of the last.
  change(APPEARANCE_KEY, { theme: "dark" });
  change(APPEARANCE_KEY, { theme: "light" });
  expect(sent).toEqual([]);
  await Bun.sleep(SEND_DELAY_MS + 50);
  expect(sent).toEqual([[APPEARANCE_KEY, { theme: "light" }]]);
  forgetPreferences();
  expect([...store.keys()]).toEqual([]);
  change(APPEARANCE_KEY, { theme: "dark" });
  await Bun.sleep(SEND_DELAY_MS + 50);
  expect(sent).toHaveLength(1);
});
