import { expect, test } from "bun:test";
import { createMemoryHistory, createRouter } from "@tanstack/react-router";
import { routeTree } from "./routeTree.gen";

/** The route the app opens for `href`, as a browser would (bun has no window). */
async function open(href: string) {
  const router = createRouter({
    routeTree,
    history: createMemoryHistory({ initialEntries: [href] }),
    isServer: false,
    origin: "http://earmark.invalid",
  });
  await router.load();
  return router.state.matches.at(-1)?.routeId;
}

test("each settings page opens directly", async () => {
  expect(await open("/settings")).toBe("/settings/");
  for (const page of ["appearance", "account", "server"] as const) {
    expect(await open(`/settings/${page}`)).toBe(`/settings/${page}`);
  }
  expect(await open("/settings/server/library?review")).toBe(
    "/settings/server_/library",
  );
});

test("the old one-page anchors open their section's page", async () => {
  expect(await open("/settings#appearance")).toBe("/settings/appearance");
  expect(await open("/settings#api-keys")).toBe("/settings/account");
  expect(await open("/settings#activity")).toBe("/settings/server");
  expect(await open("/settings#constructor")).toBe("/settings/");
});
