import { expect, test } from "bun:test";
import { syncStatus } from "./client";

test("syncStatus", () => {
  expect(syncStatus([])).toBe("Waiting for files");
  expect(syncStatus(["anchored", "guessed"])).toBe("Ready");
  expect(syncStatus(["anchored", "guessed", "unresolved"])).toBe(
    "Readable · sync 67%",
  );
});
