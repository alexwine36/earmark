import { expect, test } from "bun:test";
import { isUpgradeNote, newestFirst } from "./releases";

test("versions sort as numbers, newest first", () => {
  expect(["0.9.0", "0.10.0", "0.2.1", "1.0.0"].sort(newestFirst)).toEqual([
    "1.0.0",
    "0.10.0",
    "0.9.0",
    "0.2.1",
  ]);
});

test("breaking changes and 'Upgrading …' entries are upgrade notes", () => {
  expect(
    isUpgradeNote({
      summary: "Earmark has accounts.",
      change_type: "breaking",
    }),
  ).toBe(true);
  expect(
    isUpgradeNote({
      summary: "Upgrading behind a reverse proxy?",
      change_type: "feat",
    }),
  ).toBe(true);
  expect(
    isUpgradeNote({
      summary: "Bookmarks work in reading and listening.",
      change_type: "feat",
    }),
  ).toBe(false);
});
