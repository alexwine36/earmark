import { signInUrl } from "@repo/screens/account";
import type { DataClient, Me } from "@repo/screens/client";
import { webPlayer } from "@repo/screens/web-player";

/**
 * Rejects unless the server answers 2xx, with its message for the screen when it gives one
 * (a wrong password); a session that ran out goes to sign in first.
 */
async function check(res: Response) {
  if (res.ok) return res;
  const failure = await res.json().catch(() => null);
  if (failure?.code === "signed_out") {
    location.assign(signInUrl(location.pathname + location.search));
  }
  throw new Error(failure?.message ?? `the server answered ${res.status}`);
}

async function get<T>(url: string, missing?: T): Promise<T> {
  const res = await fetch(url);
  if (res.status === 404 && missing !== undefined) return missing;
  return (await check(res)).json();
}

/** Sends `body` as JSON; rejects unless the server answers 2xx, else gives the answer. */
async function send(
  method: string,
  url: string,
  body: unknown,
  init?: RequestInit,
) {
  const res = await fetch(url, {
    method,
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    ...init,
  });
  return check(res);
}

const book = (id: string) => `/api/books/${encodeURIComponent(id)}`;
const bookmarkUrl = (id: string, bookmark: string) =>
  `${book(id)}/bookmarks/${encodeURIComponent(bookmark)}`;
const user = (id: string) => `/api/admin/users/${encodeURIComponent(id)}`;

/** The server's API, same origin (in dev, vite proxies `/api` to the server). */
export const httpClient: DataClient = {
  auth: () => get("/api/auth"),
  signIn: async (username, password): Promise<Me> =>
    (await send("POST", "/api/auth/sign-in", { username, password })).json(),
  setup: async (code, username, password): Promise<Me> =>
    (
      await send("POST", "/api/auth/setup", { code, username, password })
    ).json(),
  signOut: async () => (await send("POST", "/api/auth/sign-out", null)).json(),
  savePreference: async (key, value) => {
    await send("PUT", `/api/me/preferences/${encodeURIComponent(key)}`, value);
  },
  apiKeys: () => get("/api/me/keys"),
  createApiKey: async (name, expiresAt) =>
    (await send("POST", "/api/me/keys", { name, expiresAt })).json(),
  revokeApiKey: async (id) => {
    await send("DELETE", `/api/me/keys/${encodeURIComponent(id)}`, null);
  },
  users: () => get("/api/admin/users"),
  createUser: async (u) => (await send("POST", "/api/admin/users", u)).json(),
  changeUser: async (id, change) =>
    (await send("PATCH", user(id), change)).json(),
  deleteUser: async (id) => {
    await send("DELETE", user(id), null);
  },
  setPassword: async (id, password) => {
    await send("PUT", `${user(id)}/password`, { password });
  },
  unlinkOidc: async (id) => {
    await send("DELETE", `${user(id)}/oidc`, null);
  },
  auditLog: () => get("/api/admin/audit"),
  listBooks: () => get("/api/library"),
  health: () => get("/api/health"),
  getBook: (id) => get(book(id)),
  getContent: (id) => get(`${book(id)}/content`),
  getMap: (id) => get(`${book(id)}/map`, null),
  getPosition: (id) => get(`${book(id)}/position`),
  search: (id, q) => get(`${book(id)}/search?q=${encodeURIComponent(q)}`),
  // keepalive: the save on page hide must outlive the page.
  savePosition: async (id, position) => {
    await send("PUT", `${book(id)}/position`, position, { keepalive: true });
  },
  // keepalive: reaching the end is noticed by a save, which may be on page hide.
  setFinished: async (id, finished, again) => {
    const url = `${book(id)}/finished${again ? "?again=true" : ""}`;
    await send(finished ? "PUT" : "DELETE", url, null, { keepalive: true });
  },
  forgetPosition: async (id) => {
    await send("DELETE", `${book(id)}/position`, null);
  },
  bookmarks: (id) => get(`${book(id)}/bookmarks`),
  addBookmark: async (id, b) =>
    (await send("POST", `${book(id)}/bookmarks`, b)).json(),
  setBookmarkNote: async (id, bookmark, note) =>
    (await send("PUT", bookmarkUrl(id, bookmark), { note })).json(),
  removeBookmark: async (id, bookmark) => {
    const res = await fetch(bookmarkUrl(id, bookmark), { method: "DELETE" });
    // Already removed (on another device) is removed.
    if (res.status !== 404) await check(res);
  },
  review: async (id, action, review) =>
    (await send("POST", `${book(id)}/${action}`, review)).json(),
  decisions: () => get("/api/library/decisions"),
  undo: async (action) => {
    await send("POST", "/api/library/decisions/undo", action);
  },
  process: async (id) => {
    await send("POST", `${book(id)}/process`, null);
  },
  assetUrl: (id, href) =>
    `${book(id)}/assets/${href.split("/").map(encodeURIComponent).join("/")}`,
  coverUrl: (id, cover, size) =>
    `${book(id)}/cover/${size}?v=${encodeURIComponent(cover)}`,
};

/** Audio file `n` of the book, in play order. */
const audioUrl = (id: string, n: number) => `${book(id)}/audio/${n}`;

export const createPlayer = (id: string, audioMs: number[]) =>
  webPlayer(audioMs, (n) => audioUrl(id, n));

type Failed = { error?: string; detail?: string };

/** The account pages' search: why the provider's sign-in failed, if it did. */
export const failedSearch = (s: Record<string, unknown>): Failed => ({
  error: typeof s.error === "string" ? s.error : undefined,
  detail: typeof s.detail === "string" ? s.detail : undefined,
});

/** That failure as the screens take it. */
export const failure = (search: Failed) =>
  search.error ? { code: search.error, detail: search.detail } : undefined;

/** The account screens' provider props, from the page's search; `next`: where to end up. */
export const providerProps = (search: Failed, next = "/") => ({
  onProvider: () =>
    location.assign(`/api/auth/oidc/start?next=${encodeURIComponent(next)}`),
  error: failure(search),
});
