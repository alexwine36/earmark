import { afterEach, expect, test } from "bun:test";
import { httpClient } from "./api";

const realFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = realFetch;
});

function serve(res: Response) {
  globalThis.fetch = (async () => res) as unknown as typeof fetch;
}

test("httpClient returns the server's library", async () => {
  serve(Response.json([{ id: "1", status: "ebookOnly" }]));
  expect(await httpClient.listBooks()).toEqual([
    { id: "1", status: "ebookOnly" },
  ] as never);
});

test("httpClient rejects on a server error", async () => {
  serve(new Response("boom", { status: 500 }));
  await expect(httpClient.listBooks()).rejects.toThrow(
    "the server answered 500",
  );
});

test("httpClient posts a review action with what was shown", async () => {
  let sent: [string, RequestInit | undefined] | undefined;
  globalThis.fetch = (async (url: string, init?: RequestInit) => {
    sent = [url, init];
    return new Response(null, { status: 409 });
  }) as unknown as typeof fetch;
  await expect(
    httpClient.review("7", "split", { seen: ["/a.epub"], key: "/a.epub" }),
  ).rejects.toThrow("the server answered 409");
  expect(sent?.[0]).toBe("/api/books/7/split");
  expect(JSON.parse(sent?.[1]?.body as string)).toEqual({
    seen: ["/a.epub"],
    key: "/a.epub",
  });
});

test("httpClient's review answers the id of the book that holds the files now", async () => {
  serve(Response.json("3"));
  expect(await httpClient.review("7", "pair", { seen: [], with: "3" })).toBe(
    "3",
  );
});

test("httpClient's process posts to the book's process endpoint", async () => {
  let sent: [string, RequestInit | undefined] | undefined;
  globalThis.fetch = (async (url: string, init?: RequestInit) => {
    sent = [url, init];
    return new Response(null, { status: 202 });
  }) as unknown as typeof fetch;
  await httpClient.process("7");
  expect([sent?.[0], sent?.[1]?.method]).toEqual([
    "/api/books/7/process",
    "POST",
  ]);
});

test("a session that ran out goes to sign in, and back after", async () => {
  let went: string | undefined;
  globalThis.location = {
    pathname: "/books/7/read",
    search: "?mode=listen",
    assign: (url: string) => {
      went = url;
    },
  } as unknown as Location;
  serve(Response.json({ code: "signed_out" }, { status: 401 }));
  await expect(httpClient.listBooks()).rejects.toThrow(
    "the server answered 401",
  );
  expect(went).toBe("/sign-in?next=%2Fbooks%2F7%2Fread%3Fmode%3Dlisten");
});

test("a refused sign-in rejects with the server's message, without leaving", async () => {
  let went: string | undefined;
  globalThis.location = {
    assign: (url: string) => {
      went = url;
    },
  } as unknown as Location;
  serve(
    Response.json(
      { code: "bad_credentials", message: "Wrong username or password." },
      { status: 401 },
    ),
  );
  await expect(httpClient.signIn("ada", "nope")).rejects.toThrow(
    "Wrong username or password.",
  );
  expect(went).toBeUndefined();
});

test("removing a bookmark already removed elsewhere counts as removed", async () => {
  serve(Response.json({ message: "no such bookmark" }, { status: 404 }));
  await httpClient.removeBookmark("7", "1");
  serve(new Response("boom", { status: 500 }));
  await expect(httpClient.removeBookmark("7", "1")).rejects.toThrow(
    "the server answered 500",
  );
});
