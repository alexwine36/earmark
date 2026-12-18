import { type DataClient, isSignedOut, type Me } from "./client";
import { webPlayer } from "./web-player";

const book = (id: string) => `/api/books/${encodeURIComponent(id)}`;
const bookmarkUrl = (id: string, bookmark: string) =>
  `${book(id)}/bookmarks/${encodeURIComponent(bookmark)}`;
const user = (id: string) => `/api/admin/users/${encodeURIComponent(id)}`;

/**
 * The server's API over HTTP at `base` (`""`: same origin), for the web app and the mobile
 * app alike; `onSignedOut` runs when the server says the session ran out.
 */
export function httpClient(base: string, onSignedOut: () => void) {
  /**
   * Rejects unless the server answers 2xx, with its message for the screen when it gives one
   * (a wrong password), and its `code` and `status` for `failure` (client.ts); a session that
   * ran out calls `onSignedOut` first.
   */
  async function check(res: Response) {
    if (res.ok) return res;
    const failure = await res.json().catch(() => null);
    if (isSignedOut(failure?.code)) onSignedOut();
    const message = failure?.message ?? `the server answered ${res.status}`;
    throw Object.assign(new Error(message), {
      code: failure?.code,
      status: res.status,
    });
  }

  async function get<T>(url: string, missing?: T): Promise<T> {
    const res = await fetch(base + url);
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
    const res = await fetch(base + url, {
      method,
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      ...init,
    });
    return check(res);
  }

  const client: DataClient = {
    auth: () => get("/api/auth"),
    signIn: async (username, password): Promise<Me> =>
      (await send("POST", "/api/auth/sign-in", { username, password })).json(),
    setup: async (code, username, password): Promise<Me> =>
      (
        await send("POST", "/api/auth/setup", { code, username, password })
      ).json(),
    mobilePending: (mobile) =>
      get(`/api/auth/mobile/pending/${encodeURIComponent(mobile)}`),
    confirmMobile: async (mobile) => {
      const url = `/api/auth/mobile/pending/${encodeURIComponent(mobile)}`;
      await send("POST", url, null);
    },
    mobileSignIn: async (mobile, username, password) =>
      (
        await send("POST", "/api/auth/mobile/sign-in", {
          mobile,
          username,
          password,
        })
      ).json(),
    signOut: async () =>
      (await send("POST", "/api/auth/sign-out", null)).json(),
    savePreference: async (key, value) => {
      await send(
        "PUT",
        `/api/me/preferences/${encodeURIComponent(key)}`,
        value,
      );
    },
    apiKeys: () => get("/api/me/keys"),
    createApiKey: async (name, expiresAt) =>
      (await send("POST", "/api/me/keys", { name, expiresAt })).json(),
    revokeApiKey: async (id) => {
      await send("DELETE", `/api/me/keys/${encodeURIComponent(id)}`, null);
    },
    devices: () => get("/api/me/devices"),
    revokeDevice: async (id) => {
      const url = `/api/me/devices/${encodeURIComponent(id)}`;
      const res = await fetch(base + url, { method: "DELETE" });
      // Already signed out (revoked elsewhere, or replaced by a new sign-in) is revoked.
      if (res.status !== 404) await check(res);
    },
    pairingCode: async () =>
      (await send("POST", "/api/me/devices/pair", null)).json(),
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
    revokeDevices: async (id) => {
      await send("DELETE", `${user(id)}/devices`, null);
    },
    auditLog: () => get("/api/admin/audit"),
    jobs: () => get("/api/admin/jobs"),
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
      const res = await fetch(base + bookmarkUrl(id, bookmark), {
        method: "DELETE",
      });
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
      `${base}${book(id)}/assets/${href.split("/").map(encodeURIComponent).join("/")}`,
    coverUrl: (id, cover, size) =>
      `${base}${book(id)}/cover/${size}?v=${encodeURIComponent(cover)}`,
  };

  /** A player for the book's audio files, in play order. */
  const createPlayer = (id: string, audioMs: number[]) =>
    webPlayer(audioMs, (n) => `${base}${book(id)}/audio/${n}`);

  return { client, createPlayer };
}
