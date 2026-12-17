import { expect, test } from "bun:test";
import {
  afterSave,
  atEnd,
  blockAtPage,
  bookPages,
  chapterPictures,
  chapterTitle,
  charStarts,
  charsPerPage,
  narratedEnd,
  pageAt,
  pictureAt,
  pictureName,
  savedMs,
  sentenceAt,
  sentenceNow,
  sentences,
  spineRanges,
  startIndex,
  through,
  unavailable,
} from "./book-state";
import type { BlockMap, ContentBlock } from "./client";
import { mockBook } from "./mock-client";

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
const saved = {
  blockId: "c",
  ms: 31_234,
  mode: "listen",
  updatedAt: 1,
} as const;

test("reading without a map keeps the saved listening time", () => {
  expect(savedMs("read", null, 1, 0, saved)).toBe(31_234);
  expect(savedMs("read", null, 1, 0, null)).toBe(0);
  expect(savedMs("read", map, 1, 0, saved)).toBe(10_000);
  expect(savedMs("listen", map, 1, 12_345, saved)).toBe(12_345);
});

test("a skipped paragraph has no sentence being read now", () => {
  const all = sentences(
    "Packing up, he left. The list was long. Milan was big.",
  );
  const as = (b: Partial<BlockMap["blocks"][number]>): BlockMap => ({
    ...map,
    blocks: map.blocks.map((x, i) => (i === 1 ? { ...x, ...b } : x)),
  });
  // At an even pace, a quarter of the way into block 1 is its first sentence: so too in a
  // guessed block that isn't skipped (most of a fully narrated book).
  expect(sentenceNow(map, 1, all, 15_000)).toBe(0);
  expect(sentenceNow(map, 1, all, 25_000)).toBe(2);
  expect(sentenceNow(as({ state: "guessed" }), 1, all, 15_000)).toBe(0);
  // Skipped: an abridged reading may leave out any of it, so none is marked as read.
  const skipped = as({ state: "guessed", skipped: true });
  expect(sentenceNow(skipped, 1, all, 15_000)).toBe(-1);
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
  expect(startIndex(blocks, saved.blockId)).toBe(2);
  expect(startIndex(blocks, undefined)).toBe(0);
  // A chapter's block the book doesn't have (an old link): the saved one, not the first.
  expect(startIndex(blocks, "gone", saved.blockId)).toBe(2);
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
  const all = sentences(text);
  expect(all).toEqual([
    "Mole had been working. ",
    "Spring was moving! ",
    "Up we go.",
  ]);
  expect(sentenceAt(all, 0)).toBe(0);
  expect(sentenceAt(all, 0.5)).toBe(1);
  expect(sentenceAt(all, 1)).toBe(2);
  expect(sentenceAt([], 0.5)).toBe(-1);
  // Exactly at the end of the first sentence: the narrator is on the next one.
  expect(sentenceAt(all, "Mole had been working. ".length / text.length)).toBe(
    1,
  );
  // One sentence: it, all the way through.
  expect(sentenceAt(["Up we go."], 0)).toBe(0);
  expect(sentenceAt(["Up we go."], 1)).toBe(0);
});

test("Listen says in a line why it can't start", () => {
  const { detail: book, content, map: bookMap } = mockBook;
  const map = bookMap;
  if (!map) throw new Error("the mock book has a map");
  expect(unavailable(book, content, map, 2)).toBeUndefined();
  expect(unavailable(book, content, null, 2)?.label).toBe("not synced");
  expect(
    unavailable({ ...book, audioMs: [], status: "ebookOnly" }, content, map, 2)
      ?.reason,
  ).toBe("This book has no audiobook.");
  // Chapter I not synced: sync starts at chapter II.
  const late = structuredClone(map);
  for (const b of late.blocks.slice(0, 10))
    Object.assign(b, { state: "unresolved", startMs: null });
  expect(unavailable(book, content, late, 2)).toEqual({
    label: "not synced here",
    reason: "Audio sync starts at II. The Open Road.",
  });
  const none = structuredClone(late);
  for (const b of none.blocks)
    Object.assign(b, { state: "unresolved", startMs: null });
  expect(unavailable(book, content, none, 2)?.reason).toBe(
    "Audio sync doesn't reach this part of the book yet.",
  );
});

test("the end is the last narrated block, or the audio's last seconds", () => {
  const titled = (titles: string[]) =>
    titles.flatMap((t, spine): ContentBlock[] => [
      { id: `${spine}h`, spine, kind: "heading", text: t },
      { id: `${spine}p`, spine, kind: "paragraph", text: "x" },
    ]);
  // The notes and the index aren't narrated: the end is Two's last block.
  const end = narratedEnd(titled(["One", "Two", "Notes", "Index"]));
  expect(end).toBe(3);
  expect(atEnd(end, 2, "read", 0, 0)).toBe(false);
  expect(atEnd(end, 3, "read", 0, 0)).toBe(true);
  // Jumping to the notes or the index from mid-book isn't the end.
  expect(atEnd(end, 4, "read", 0, 0)).toBe(false);
  expect(atEnd(end, 7, "read", 0, 0)).toBe(false);
  // An audiobook alone: its last 30 s, while listening; a short one, its second half.
  const none = narratedEnd([]);
  expect(atEnd(none, 0, "listen", 60_000, 100_000)).toBe(false);
  expect(atEnd(none, 0, "listen", 75_000, 100_000)).toBe(true);
  expect(atEnd(none, 0, "read", 75_000, 100_000)).toBe(false);
  expect(atEnd(none, 0, "listen", 0, 20_000)).toBe(false);
  expect(atEnd(none, 0, "listen", 10_000, 20_000)).toBe(true);
});

test("a book finishes at its end; one finished before stays so until the reader moves on", () => {
  const at = (blockId: string, ms = 0) => ({ blockId, ms });
  // Read to the end: finished, and paging back doesn't undo it.
  let s = afterSave({ finished: false }, at("a"), false);
  expect(s.finished).toBe(false);
  s = afterSave(s, at("z"), true);
  expect(s.finished).toBe(true);
  expect(afterSave(s, at("y"), false).finished).toBe(true);
  // Opened finished at "a": saves there keep it finished and keep where it opened.
  s = afterSave({ finished: true, from: at("a") }, at("a"), false);
  expect(s).toEqual({ finished: true, from: at("a") });
  // Moved on: reading again, until the end finishes it again.
  s = afterSave(s, at("b"), false);
  expect(s).toEqual({ finished: false });
  expect(afterSave(s, at("a"), false).finished).toBe(false);
  expect(afterSave(s, at("z"), true).finished).toBe(true);
  // Listening moves on by time, the block aside.
  s = afterSave({ finished: true, from: at("", 0) }, at("", 2000), false);
  expect(s.finished).toBe(false);
});

test("a picture is named by its caption, else alt text that says something", () => {
  const img = (id: string, text: string): ContentBlock => ({
    id,
    spine: 0,
    kind: "image",
    href: `${id}.jpg`,
    text,
  });
  const para = (id: string, text: string): ContentBlock => ({
    id,
    spine: 0,
    kind: "paragraph",
    text,
  });
  const book = [
    img("a", "Image"),
    para("b", "Fig. 21. Machine for pushing away ladders."),
    img("c", "A horse"),
    para("d", "Leonardo drew it."),
    img("e", "img3"),
    img("f", ""),
    para("0:/html[1]/body[1]/figure[1]/figcaption[1]:0-9", "Two studies"),
    img("g", ""),
    para("h", "Figures of speech aside, he drew."),
  ];
  expect(pictureName(book, 0)).toBe(
    "Fig. 21. Machine for pushing away ladders.",
  );
  expect(pictureName(book, 2)).toBe("A horse");
  // Two pictures share the caption after them.
  expect(pictureName(book, 4)).toBe("Two studies");
  expect(pictureName(book, 5)).toBe("Two studies");
  expect(pictureName(book, 7)).toBeUndefined();
});

const pic = (kind: ContentBlock["kind"], text = "x", spine = 0) =>
  ({ id: text, spine, kind, href: "p.jpg", text }) as ContentBlock;
/** Whether a picture shows at each block of `book` (one chapter), and which. */
const windowOf = (book: ContentBlock[], map: BlockMap | null = null) => {
  const keys = book.map(() => 0);
  const list = chapterPictures(book, keys, 0);
  return book.map((_, i) => {
    const { last, on } = pictureAt(book, keys, list, i, map);
    return on ? last : "-";
  });
};

test("a picture shows from the paragraph that mentions its label, through two after it", () => {
  const book = [
    pic("heading", "One"),
    pic("paragraph", "Fig. 2 comes later; nothing here."),
    pic("paragraph", "The machine (see FIG. 21) pushed the ladders away."),
    pic("paragraph"),
    pic("image"),
    pic("paragraph", "Fig. 21. Machine for pushing away ladders."),
    pic("paragraph"),
    pic("paragraph"),
    pic("paragraph"),
  ];
  expect(windowOf(book)).toEqual(["-", "-", 0, 0, 0, 0, 0, 0, "-"]);
});

test("a picture no paragraph mentions shows from the text just before it", () => {
  const book = [
    pic("heading", "One"),
    pic("paragraph"),
    pic("paragraph"),
    pic("image"),
    pic("paragraph"),
    pic("paragraph"),
    pic("paragraph"),
  ];
  expect(windowOf(book)).toEqual(["-", "-", 0, 0, 0, 0, "-"]);
  // Past it, the last one reached, for the Picture button; none before the first.
  const keys = book.map(() => 0);
  expect(pictureAt(book, keys, [3], 6, null)).toEqual({ last: 0, on: false });
  expect(pictureAt(book, keys, [3], 1, null)).toEqual({ last: -1, on: false });
});

test("where two pictures' windows overlap, the one the narration heads for shows", () => {
  const book = [
    pic("paragraph"),
    pic("image"),
    pic("paragraph", "The river is in plate II."),
    pic("paragraph"),
    pic("image"),
    pic("paragraph", "Plate II. The river."),
    pic("paragraph"),
  ];
  expect(windowOf(book)).toEqual([0, 0, 1, 1, 1, 1, 1]);
});

test("a picture in a stretch the narrator skips shows once the narration is past it", () => {
  const book = [
    pic("paragraph"),
    pic("paragraph"),
    pic("paragraph"),
    pic("image"),
    pic("paragraph"),
    pic("paragraph"),
    pic("paragraph"),
    pic("paragraph"),
  ];
  const skips = [2, 3, 4, 5];
  const map = {
    blocks: book.map((_, j) => ({
      id: "",
      state: "guessed",
      skipped: skips.includes(j),
    })),
  } as unknown as BlockMap;
  // Unskipped, it would be gone by block 6.
  expect(windowOf(book)).toEqual(["-", "-", 0, 0, 0, 0, "-", "-"]);
  expect(windowOf(book, map)).toEqual(["-", "-", 0, 0, 0, 0, 0, 0]);
});

test("an img without a src is no picture", () => {
  const book = [
    pic("paragraph"),
    { id: "z", spine: 0, kind: "image", href: "", text: "" } as ContentBlock,
    pic("paragraph"),
  ];
  expect(chapterPictures(book, [7, 7, 7], 7)).toEqual([]);
  expect(windowOf(book)).toEqual(["-", "-", "-"]);
});
