import { expect, test } from "bun:test";
import {
  blockAtPage,
  bookPages,
  chapterTitle,
  charStarts,
  charsPerPage,
  pageAt,
  savedMs,
  sentenceAt,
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
  expect([...spineRanges(blocks)]).toEqual([
    [0, [0, 1]],
    [1, [2, 3]],
  ]);
  expect(startIndex(blocks, saved)).toBe(2);
  expect(startIndex(blocks, null)).toBe(0);
});

test("book pages are estimated from the open chapter", () => {
  const text = (n: number, spine: number): ContentBlock => ({
    id: `${spine}:${n}`,
    spine,
    kind: "paragraph",
    text: "x".repeat(n),
  });
  // Chapters of 100, 300 (open, 3 pages) and 200 characters.
  const book = [text(100, 0), text(200, 1), text(100, 1), text(200, 2)];
  const starts = charStarts(book);
  expect(starts).toEqual([0, 100, 300, 400, 600]);
  const pages = bookPages(starts, 1, 2, 3, 100);
  expect(pages).toMatchObject({ before: 1, total: 6 });
  expect(blockAtPage(starts, pages, 0)).toBe(0);
  expect(blockAtPage(starts, pages, 4)).toBe(3);
  expect(blockAtPage(starts, pages, 5)).toBe(3);
  // Back the other way, for the blocks outside the open chapter.
  expect(pageAt(starts, pages, 0)).toBe(0);
  expect(pageAt(starts, pages, 3)).toBe(4);
  for (const i of [0, 3])
    expect(blockAtPage(starts, pages, pageAt(starts, pages, i))).toBe(i);
  // Short chapters either side of the open one round to no pages; their blocks still get
  // one of the book's pages, never p. 0 or one past the end.
  const short = [text(40, 0), text(1000, 1), text(40, 2)];
  const s2 = charStarts(short);
  const p2 = bookPages(s2, 1, 1, 10, 100);
  expect(p2).toMatchObject({ before: 0, total: 10 });
  expect(pageAt(s2, p2, 0)).toBe(0);
  expect(pageAt(s2, p2, 2)).toBe(9);
  // A short chapter (a part title) doesn't set the page size: 8 characters on one page
  // would make a 500,000-character book 62,500 pages long.
  expect(charsPerPage([[8, 1]], 1200)).toBe(1200);
  expect(
    charsPerPage(
      [
        [8, 1],
        [3000, 3],
        [1000, 2],
      ],
      1200,
    ),
  ).toBe(800);
  // An image-only chapter still counts as pages.
  expect(
    charStarts([{ id: "i", spine: 0, kind: "image", text: "", href: "a.png" }]),
  ).toEqual([0, 1000]);
});

test("the sentence being read now", () => {
  const text = "Mole had been working. Spring was moving! Up we go.";
  expect(sentenceAt(text, 0)).toBe("Mole had been working.");
  expect(sentenceAt(text, 0.5)).toBe("Spring was moving!");
  expect(sentenceAt(text, 1)).toBe("Up we go.");
  expect(sentenceAt("", 0.5)).toBe("");
});
