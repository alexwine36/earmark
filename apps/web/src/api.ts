import { signInUrl } from "@repo/screens/account";
import type { DataClient, Me } from "@repo/screens/client";
import { webPlayer } from "@repo/screens/web-player";

/** Rejects unless the server answers 2xx; a session that ran out goes to sign in first. */
function check(res: Response) {
  if (res.status === 401) {
    location.assign(signInUrl(location.pathname + location.search));
  }
  if (!res.ok) throw new Error(`the server answered ${res.status}`);
  return res;
}

async function get<T>(url: string, missing?: T): Promise<T> {
  const res = await fetch(url);
  if (res.status === 404 && missing !== undefined) return missing;
  return check(res).json();
}

/** Posts to the sign-in routes; a refusal rejects with the server's message for the screen. */
async function account(url: string, body: unknown) {
  const res = await fetch(url, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  if (res.ok) return res;
  const failure = await res.json().catch(() => null);
  throw new Error(failure?.message ?? `the server answered ${res.status}`);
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

/** The server's API, same origin (in dev, vite proxies `/api` to the server). */
export const httpClient: DataClient = {
  auth: () => get("/api/auth"),
  signIn: async (username, password): Promise<Me> =>
    (await account("/api/auth/sign-in", { username, password })).json(),
  setup: async (code, username, password): Promise<Me> =>
    (await account("/api/auth/setup", { code, username, password })).json(),
  signOut: async () => {
    await account("/api/auth/sign-out", null);
  },
  savePreference: async (key, value) => {
    await send("PUT", `/api/me/preferences/${encodeURIComponent(key)}`, value);
  },
  listBooks: () => get("/api/library"),
  health: () => get("/api/health"),
  getBook: (id) => get(book(id)),
  getContent: (id) => get(`${book(id)}/content`),
  getMap: (id) => get(`${book(id)}/map`, null),
  getPosition: (id) => get(`${book(id)}/position`),
  // keepalive: the save on page hide must outlive the page.
  savePosition: async (id, position) => {
    await send("PUT", `${book(id)}/position`, position, { keepalive: true });
  },
  review: async (id, action, review) =>
    (await send("POST", `${book(id)}/${action}`, review)).json(),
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
