import { expect, test } from "bun:test";
import { chapters, positionWords, syncedThrough } from "./chapters";
import { mockBook } from "./mock-client";

const { content, map } = mockBook;

test("each chapter takes its title and its blocks' most common sync state", () => {
  expect(chapters(content, map)).toEqual([
    { spine: 0, title: "I. The River Bank", state: "anchored" },
    { spine: 1, title: "II. The Open Road", state: "guessed" },
    // Three sure blocks and three not synced: a tie counts as not synced.
    { spine: 2, title: "III. The Wild Wood", state: "unresolved" },
  ]);
  const empty = { blocks: [], anchors: [] };
  expect(chapters(content.slice(0, 1), empty)[0]?.state).toBe("unresolved");
  expect(chapters(content, null).map((c) => c.state)).toEqual([
    undefined,
    undefined,
    undefined,
  ]);
});

test("sync reaches as far as the first chapter that isn't synced", () => {
  expect(
    syncedThrough([
      { spine: 1, title: "1", state: "anchored" },
      { spine: 2, title: "2", state: "guessed" },
      { spine: 3, title: "3", state: "unresolved" },
      { spine: 4, title: "4", state: "anchored" },
    ]),
  ).toBe(2);
  expect(syncedThrough([{ spine: 1, title: "1" }])).toBe(0);
});

test("the position in words names the chapter and the time left in it", () => {
  const block = content[2];
  if (!block || !map) throw new Error("fixture");
  const ms = map.blocks[2]?.startMs ?? 0;
  const at = { blockId: block.id, ms, mode: "read" as const, updatedAt: 1 };
  expect(positionWords(content, map, at, 10 * 60_000)).toMatch(
    /^I\. The River Bank · (about \d+ min|less than a minute) left in the chapter$/,
  );
  expect(positionWords(content, map, null, 0)).toBe("Not started");
  expect(positionWords([], null, { ...at, ms: 0 }, 30 * 60_000)).toBe(
    "about 30 min left",
  );
});
