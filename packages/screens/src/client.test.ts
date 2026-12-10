import { afterEach, expect, test } from "bun:test";
import { httpClient, statusLine } from "./client";

const realFetch = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = realFetch;
});

function serve(res: Response) {
  globalThis.fetch = (async () => res) as unknown as typeof fetch;
}

test("statusLine uses ux.md's copy", () => {
  expect(statusLine.audiobookMissing.text).toBe("Waiting for the audiobook");
  expect(statusLine.imported.dot).toBe("bg-success");
});

test("httpClient returns the server's library", async () => {
  serve(Response.json([{ id: "hc:1", status: "wanted" }]));
  expect(await httpClient.listBooks()).toEqual([
    { id: "hc:1", status: "wanted" },
  ] as never);
});

test("httpClient rejects on a server error", async () => {
  serve(new Response("boom", { status: 500 }));
  await expect(httpClient.listBooks()).rejects.toThrow(
    "the server answered 500",
  );
});
