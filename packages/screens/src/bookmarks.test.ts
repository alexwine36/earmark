import { expect, test } from "bun:test";
import type { Bookmark } from "@repo/bindings";
import {
  bookmarkAt,
  bookmarkIndex,
  bookmarkNear,
  bookmarkOpen,
  bookmarkRows,
} from "./bookmarks";
import { mockBook } from "./mock-client";
import { timeOf } from "./sync";

const { content: blocks, map } = mockBook;
const mark = (blockId: string, ms: number | null, id = "1"): Bookmark => ({
  id,
  blockId,
  ms,
  note: null,
  createdAt: 0,
});
const at = (i: number) => blocks[i]?.id ?? "";

test("a place is marked once per block, whatever the playhead", () => {
  const list = [mark(at(3), 12_000)];
  expect(bookmarkAt(list, blocks, map, 3)).toBe(list[0]);
  expect(bookmarkAt(list, blocks, map, 4)).toBeUndefined();
});

test("by time, a bookmark marks the 10 s either side of it, the nearest first", () => {
  const near = [mark("", 19_900, "a"), mark("", 35_000, "b")];
  expect(bookmarkNear(near, 20_000)?.id).toBe("a");
  // 0:19.9 and 0:29.9 are the same place; 0:30.0 is the next one.
  expect(bookmarkNear(near.slice(0, 1), 29_900)?.id).toBe("a");
  expect(bookmarkNear(near.slice(0, 1), 30_000)).toBeUndefined();
  expect(bookmarkNear(near, 29_900)?.id).toBe("b");
  expect(bookmarkNear(near, 46_000)).toBeUndefined();
  // Set while reading: no time, so never here by time, not even at 0:00.
  expect(bookmarkNear([mark(at(3), null)], 0)).toBeUndefined();
});

test("a bookmark opens at its block when reading, and at its time when listening", () => {
  const listened = mark(at(5), 31_000);
  expect(bookmarkOpen(listened, "read", blocks, map)).toEqual([
    "read",
    { block: at(5) },
  ]);
  expect(bookmarkOpen(listened, "listen", blocks, map)).toEqual([
    "listen",
    { block: at(5), ms: 31_000 },
  ]);
  // Set while reading: Listen starts at the block, which the player times from the map.
  expect(bookmarkOpen(mark(at(5), null), "listen", blocks, map)).toEqual([
    "listen",
    { block: at(5) },
  ]);
  // No block to read at (an audiobook alone, or the block gone): Listen at its time.
  expect(bookmarkOpen(mark("", 31_000), "listen", [], null)).toEqual([
    "listen",
    { block: undefined, ms: 31_000 },
  ]);
  expect(bookmarkOpen(mark("gone", 31_000), "read", blocks, null)).toEqual([
    "listen",
    { block: undefined, ms: 31_000 },
  ]);
});

test("a bookmark set in the audiobook before pairing finds its block through the map", () => {
  if (!map) throw new Error("the fixture has a map");
  const t = timeOf(map, 6);
  expect(bookmarkIndex(blocks, map, mark("", t))).toBe(6);
  expect(bookmarkOpen(mark("", t), "read", blocks, map)).toEqual([
    "read",
    { block: at(6) },
  ]);
  expect(bookmarkIndex(blocks, null, mark("", t))).toBe(-1);
  // So the reader shows its block as marked, and a tap there unmarks it.
  const paired = [mark("", t)];
  expect(bookmarkAt(paired, blocks, map, 6)).toBe(paired[0]);
});

test("rows go in book order, one without a place last; without text, only those with a time", () => {
  const list = [
    mark("gone", null, "gone"),
    mark(at(9), null, "nine"),
    mark(at(2), 5_000, "two"),
  ];
  const ids = (r: { b: Bookmark }[]) => r.map((x) => x.b.id);
  expect(ids(bookmarkRows(list, blocks, map))).toEqual(["two", "nine", "gone"]);
  expect(ids(bookmarkRows(list, [], null))).toEqual(["two"]);
});
