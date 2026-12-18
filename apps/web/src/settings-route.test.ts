import { afterEach, expect, test } from "bun:test";
import { createMemoryHistory, createRouter } from "@tanstack/react-router";
import { lastLibrary } from "./library-filter";
import { routeTree } from "./routeTree.gen";

/** A window `width` px wide without its scrollbar (bun has no window). */
function width(width: number) {
  globalThis.document = {
    documentElement: { clientWidth: width },
  } as unknown as Document;
}
afterEach(() => {
  // @ts-expect-error: bun has no document, as before each test.
  delete globalThis.document;
});

/** The route the app opens for `href`, as a browser would. */
async function open(href: string) {
  const router = createRouter({
    routeTree,
    history: createMemoryHistory({ initialEntries: [href] }),
    isServer: false,
    origin: "http://earmark.invalid",
  });
  await router.load();
  const match = router.state.matches.at(-1);
  expect(match?.status).toBe("success");
  return match;
}
const route = async (href: string) => (await open(href))?.routeId;

test("each settings page opens directly", async () => {
  width(390);
  expect(await route("/settings")).toBe("/settings/");
  for (const page of ["appearance", "account", "server"] as const) {
    expect(await route(`/settings/${page}`)).toBe(`/settings/${page}`);
  }
  expect(await route("/settings/server/library?review")).toBe(
    "/settings/server_/library",
  );
  expect(await route("/settings/server/jobs")).toBe("/settings/server_/jobs");
});

test("beside the sidebar, settings opens its first page", async () => {
  width(1023);
  expect(await route("/settings")).toBe("/settings/");
  width(1024);
  expect(await route("/settings")).toBe("/settings/appearance");
});

test("the old one-page anchors open their section's page", async () => {
  width(390);
  expect(await route("/settings#appearance")).toBe("/settings/appearance");
  expect(await route("/settings#api-keys")).toBe("/settings/account");
  expect(await route("/settings#activity")).toBe("/settings/server");
  expect(await route("/settings#constructor")).toBe("/settings/");
});

test("the library keeps a known filter, for a book's Back too, and drops others", async () => {
  expect((await open("/?filter=reading"))?.search).toEqual({
    filter: "reading",
  });
  expect(lastLibrary.filter).toBe("reading");
  expect((await open("/?filter=bogus"))?.search).toEqual({});
  expect(lastLibrary.filter).toBeUndefined();
});
