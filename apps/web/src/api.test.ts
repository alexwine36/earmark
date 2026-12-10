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
