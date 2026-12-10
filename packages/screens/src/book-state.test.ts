import { expect, test } from "bun:test";
import {
  chapterTitle,
  readPercent,
  savedMs,
  spineRanges,
  startIndex,
  through,
  unavailable,
} from "./book-state";
import type { BlockMap, BookDetail, ContentBlock } from "./client";

const blocks: ContentBlock[] = [
  { id: "a", spine: 0, kind: "heading", text: "One" },
  { id: "b", spine: 0, kind: "paragraph", text: "x" },
  { id: "c", spine: 1, kind: "paragraph", text: "y" },
  { id: "d", spine: 1, kind: "heading", text: "Two" },
];
const map: BlockMap = {
  blocks: [
    { id: "a", state: "anchored", startMs: 0 },
    { id: "b", state: "anchored", startMs: 10_000 },
    { id: "c", state: "anchored", startMs: 30_000 },
    { id: "d", state: "unresolved", startMs: null },
  ],
  anchors: [
    [0, 0],
    [30_000, 2],
  ],
};
const book = { audioMs: [60_000], status: "ready" } as BookDetail;
const saved = {
  blockId: "c",
  ms: 31_234,
  mode: "listen",
  updatedAt: 1,
} as const;

test("Listen explains why it can't start", () => {
  expect(unavailable(book, map, 1)).toBeUndefined();
  expect(unavailable(book, null, 1)?.label).toBe("not synced");
  expect(unavailable({ ...book, audioMs: [] }, map, 1)?.label).toBe("no audio");
  const unsynced = structuredClone(map);
  for (const b of unsynced.blocks) b.state = "unresolved";
  expect(unavailable(book, unsynced, 1)?.label).toBe("not synced here");
});

test("reading without a map keeps the saved listening time", () => {
  expect(savedMs("read", null, 1, 0, saved)).toBe(31_234);
  expect(savedMs("read", null, 1, 0, null)).toBe(0);
  expect(savedMs("read", map, 1, 0, saved)).toBe(10_000);
  expect(savedMs("listen", map, 1, 12_345, saved)).toBe(12_345);
});

test("chapter, progress and place", () => {
  expect(through(map, 1, 15_000)).toBe(0.25);
  expect(through(map, 1, 99_000)).toBe(1);
  expect(through(null, 1, 15_000)).toBe(0);
  expect(chapterTitle(blocks, 2)).toBe("Two");
  expect(readPercent(3, 4)).toBe(100);
  expect([...spineRanges(blocks)]).toEqual([
    [0, [0, 1]],
    [1, [2, 3]],
  ]);
  expect(startIndex(blocks, saved)).toBe(2);
  expect(startIndex(blocks, null)).toBe(0);
});
