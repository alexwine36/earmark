import { afterEach, expect, test } from "bun:test";
import { failure } from "./client";
import { httpClient } from "./http-client";

const realFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = realFetch;
});

const base = "earmark-server://localhost";

test("every request and media URL goes to the client's base", async () => {
  const asked: string[] = [];
  globalThis.fetch = (async (url: string) => {
    asked.push(url);
    return Response.json([]);
  }) as unknown as typeof fetch;
  const { client } = httpClient(base, () => {});
  await client.listBooks();
  await client.removeBookmark("7", "b");
  expect(asked).toEqual([
    `${base}/api/library`,
    `${base}/api/books/7/bookmarks/b`,
  ]);
  expect(client.coverUrl("7", "c", "grid")).toBe(
    `${base}/api/books/7/cover/grid?v=c`,
  );
  expect(client.assetUrl("7", "img/a b.png")).toBe(
    `${base}/api/books/7/assets/img/a%20b.png`,
  );
});

test.each(["signed_out", "bad_key"])(
  "a %s answer calls onSignedOut, and still rejects",
  async (code) => {
    globalThis.fetch = (async () =>
      Response.json(
        { code, message: "Sign in again." },
        { status: 401 },
      )) as unknown as typeof fetch;
    let out = 0;
    const { client } = httpClient(base, () => out++);
    await expect(client.listBooks()).rejects.toThrow("Sign in again.");
    expect(out).toBe(1);
  },
);

test("revoking a device that's already gone is done, not an error", async () => {
  let status = 404;
  globalThis.fetch = (async () =>
    Response.json(
      { code: "not_found", message: "no such device" },
      { status },
    )) as unknown as typeof fetch;
  const { client } = httpClient(base, () => {});
  await client.revokeDevice("2");
  status = 500;
  await expect(client.revokeDevice("2")).rejects.toThrow();
});

/** Why `listBooks` failed, as the library screen tells it, with `fetch` doing `answer`. */
async function failedWith(answer: () => Promise<Response>) {
  globalThis.fetch = answer as unknown as typeof fetch;
  const { client } = httpClient(base, () => {});
  return client.listBooks().then(
    () => "loaded",
    (e) => failure(e),
  );
}

test.each([
  // No answer at all: fetch's own TypeError (the web app, the server down).
  [
    "fetch failed",
    () => Promise.reject(new TypeError("Load failed")),
    "unreachable",
  ],
  // The mobile app's proxy, its refresh unanswered (the first launch on iOS, #133).
  [
    "the app's unreachable",
    async () =>
      Response.json(
        { code: "unreachable", message: "The server can't be reached: …" },
        { status: 502 },
      ),
    "unreachable",
  ],
  // A reverse proxy in front of a stopped server: no code of the server's.
  [
    "a proxy's 502",
    async () => new Response("<html>", { status: 502 }),
    "unreachable",
  ],
  [
    "signed out",
    async () =>
      Response.json({ code: "signed_out", message: "x" }, { status: 401 }),
    "signedOut",
  ],
  [
    "the server's own failure",
    async () =>
      Response.json({ code: "internal", message: "x" }, { status: 500 }),
    "server",
  ],
] as const)("%s is told apart", async (_, answer, kind) => {
  expect(await failedWith(answer)).toBe(kind);
});
