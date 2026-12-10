import { expect, test } from "bun:test";
import type { BlockMap, State } from "@repo/bindings";
import {
  blockAt,
  blockAtLine,
  chapterSpan,
  globalMs,
  listenStart,
  locate,
  readLanding,
} from "./sync";

const block = (state: State, startMs: number | null, i: number) => ({
  id: `b${i}`,
  state,
  startMs,
});
// Front matter, a sure block, two guessed, a sure block, then an unsynced tail.
const map: BlockMap = {
  blocks: (
    [
      ["unresolved", null],
      ["anchored", 10_000],
      ["guessed", 40_000],
      ["guessed", 70_000],
      ["anchored", 100_000],
      ["unresolved", null],
      ["unresolved", null],
    ] as const
  ).map(([s, t], i) => block(s, t, i)),
  anchors: [
    [10_200, 1],
    [100_300, 4],
  ],
};

test("global time maps to a file and back", () => {
  expect(locate([1000, 2000], 1500)).toEqual({ file: 1, offset: 500 });
  expect(locate([1000, 2000], 999)).toEqual({ file: 0, offset: 999 });
  // Past the end: clamped to the last file's end.
  expect(locate([1000, 2000], 5000)).toEqual({ file: 1, offset: 2000 });
  expect(globalMs([1000, 2000], 1, 500)).toBe(1500);
});

test("start time follows the block's state", () => {
  // Anchored: 1.5 s before the block.
  expect(listenStart(map, 1)).toEqual({ kind: "anchored", index: 1, ms: 8500 });
  // Guessed: early, but never more than 20 s early...
  expect(listenStart(map, 2)?.ms).toBe(20_000);
  expect(listenStart(map, 3)?.ms).toBe(50_000);
  // ...nor before the previous anchor.
  const near = structuredClone(map);
  near.blocks[2] = block("guessed", 15_000, 2);
  expect(listenStart(near, 2)?.ms).toBe(10_200);
  // Unresolved: the last sure block before it.
  expect(listenStart(map, 6)).toEqual({
    kind: "unresolved",
    index: 4,
    ms: 98_500,
  });
  // Nothing synced before it: no start.
  expect(listenStart(map, 0)).toBeNull();
});

test("block at time looks ahead by the lead-in", () => {
  expect(blockAt(map, 5000)).toBe(-1);
  expect(blockAt(map, 8500)).toBe(1);
  expect(blockAt(map, 69_000)).toBe(3);
  expect(blockAt(map, 500_000)).toBe(4);
});

test("landing in the reader shows how sure it is", () => {
  expect(readLanding(map, 20_000)).toEqual({
    kind: "anchored",
    index: 1,
    lo: 1,
    hi: 1,
  });
  // Guessed: the error range between the anchors.
  expect(readLanding(map, 50_000)).toEqual({
    kind: "guessed",
    index: 2,
    lo: 2,
    hi: 3,
  });
  // Past the last sure block into an unsynced stretch: land at the sure block.
  expect(readLanding(map, 500_000)?.kind).toBe("unresolved");
  expect(readLanding(map, 1000)).toBeNull();
});

test("chapter span runs from its first timed block to the next chapter's", () => {
  expect(chapterSpan([0, 1, 1, 1, 2, 2, 2], map, 2, 900_000)).toEqual([
    10_000, 100_000,
  ]);
  expect(chapterSpan([0, 1, 1, 1, 2, 2, 2], map, 5, 900_000)).toEqual([
    100_000, 900_000,
  ]);
});

test("the reading line picks the block it crosses on the visible page", () => {
  const boxes = [
    { index: 0, top: 0, left: 0 }, // ends on page 1
    { index: 1, top: 300, left: 0 }, // starts on page 1, runs onto page 2
    { index: 1, top: 0, left: 400 },
    { index: 2, top: 120, left: 400 },
    { index: 3, top: 500, left: 400 },
  ];
  expect(blockAtLine(boxes, 240, 0, 400)).toBe(0);
  expect(blockAtLine(boxes, 240, 400, 800)).toBe(2);
  expect(blockAtLine(boxes, 100, 400, 800)).toBe(1);
  expect(blockAtLine(boxes, 240, 800, 1200)).toBeUndefined();
});
