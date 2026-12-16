import { expect, test } from "bun:test";
import type { Bookmark } from "@repo/bindings";
import { bookmarkAt, bookmarkIndex, bookmarkOpen } from "./bookmarks";
import { mockBook } from "./mock-client";
import { timeOf } from "./sync";

const { content: blocks, map } = mockBook;
const mark = (blockId: string, ms: number | null): Bookmark => ({
  id: "1",
  blockId,
  ms,
  note: null,
  createdAt: 0,
});
const at = (i: number) => blocks[i]?.id ?? "";

test("a place is marked once per block, whatever the playhead; without text, per 10 s", () => {
  const list = [mark(at(3), 12_000)];
  expect(bookmarkAt(list, blocks, map, 3, 0)).toBe(list[0]);
  expect(bookmarkAt(list, blocks, map, 4, 0)).toBeUndefined();
  const audio = [mark("", 12_000)];
  expect(bookmarkAt(audio, [], null, -1, 1)).toBe(audio[0]);
  expect(bookmarkAt(audio, [], null, -1, 2)).toBeUndefined();
});

test("a bookmark opens at its block when reading, and at its time when listening", () => {
  const listened = mark(at(5), 31_000);
  expect(bookmarkOpen(listened, "read", blocks, map)).toEqual({
    block: at(5),
  });
  expect(bookmarkOpen(listened, "listen", blocks, map)).toEqual({
    block: at(5),
    ms: 31_000,
  });
  // Set while reading: Listen starts at the block, which the player times from the map.
  expect(bookmarkOpen(mark(at(5), null), "listen", blocks, map)).toEqual({
    block: at(5),
  });
  // An audiobook alone: its time.
  expect(bookmarkOpen(mark("", 31_000), "listen", [], null)).toEqual({
    ms: 31_000,
  });
});

test("a bookmark set in the audiobook before pairing finds its block through the map", () => {
  if (!map) throw new Error("the fixture has a map");
  const t = timeOf(map, 6);
  expect(bookmarkIndex(blocks, map, mark("", t))).toBe(6);
  expect(bookmarkOpen(mark("", t), "read", blocks, map)).toEqual({
    block: at(6),
  });
  expect(bookmarkIndex(blocks, null, mark("", t))).toBe(-1);
  // So the reader shows its block as marked, and a tap there unmarks it.
  const paired = [mark("", t)];
  expect(bookmarkAt(paired, blocks, map, 6, 0)).toBe(paired[0]);
});
