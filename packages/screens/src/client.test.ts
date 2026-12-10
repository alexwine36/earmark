import { expect, test } from "bun:test";
import { statusLine } from "./client";

test("statusLine uses ux.md's copy", () => {
  expect(statusLine.audiobookMissing.text).toBe("Waiting for the audiobook");
  expect(statusLine.imported.dot).toBe("bg-success");
});
