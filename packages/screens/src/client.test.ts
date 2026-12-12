import { expect, test } from "bun:test";
import { statusLine } from "./client";

test("statusLine uses ux.md's copy", () => {
  expect(statusLine.ebookOnly.text).toBe("Ebook");
  expect(statusLine.imported.dot).toBe("bg-success");
});
