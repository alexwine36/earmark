import { expect, test } from "bun:test";
import { chapterTitle, toc } from "./book-state";
import { chapters, placeOf, placeWords, syncedThrough } from "./chapters";
import type { BlockMap, ContentBlock } from "./client";
import { mockBook } from "./mock-client";

const { content, map } = mockBook;

/** A book of spine items: a heading's text, `null` for untitled text, `"img"` for a picture. */
function book(...items: (string | null)[]) {
  const blocks: ContentBlock[] = [];
  for (const [spine, item] of items.entries()) {
    const id = () => `${spine}:${blocks.length}`;
    if (item === "img")
      blocks.push({ id: id(), spine, kind: "image", href: "c.jpg", text: "" });
    else {
      if (item) blocks.push({ id: id(), spine, kind: "heading", text: item });
      blocks.push({ id: id(), spine, kind: "paragraph", text: "Text." });
    }
  }
  return blocks;
}

/** A map with every block anchored, a minute apart, but for blocks `unsynced`. */
const mapOf = (blocks: ContentBlock[], unsynced: number[] = []): BlockMap => ({
  blocks: blocks.map((b, i) =>
    unsynced.includes(i)
      ? { id: b.id, state: "unresolved", startMs: null }
      : { id: b.id, state: "anchored", startMs: i * 60_000 },
  ),
  anchors: [],
});

// Cover, title page, Contents, Introduction and its second file, Chapter 1, About the author
// and a page after it.
const headed = book(
  "img",
  null,
  "Contents",
  "Introduction",
  null,
  "CHAPTER 1",
  "About the Author",
  null,
);

test("chapters are the headed items; front matter is left out", () => {
  expect(toc(headed)).toEqual([
    // Introduction runs on through its untitled second file (blocks 6 and 7).
    { title: "Introduction", first: 4, last: 6 },
    { title: "CHAPTER 1", first: 7, last: 8 },
  ]);
  // The untitled file takes the chapter's name, not a number of its own.
  expect(chapterTitle(headed, 6)).toBe("Introduction");
  expect(chapterTitle(headed, 1)).toBeUndefined();
});

test("a book without headings numbers its items, past the cover", () => {
  expect(toc(book("img", null, null)).map((c) => c.title)).toEqual([
    "Chapter 1",
    "Chapter 2",
  ]);
  // Only front matter is headed: the untitled items are still the chapters.
  expect(toc(book("img", "Contents", null, null)).map((c) => c.title)).toEqual([
    "Chapter 1",
    "Chapter 2",
  ]);
  // Untitled title and copyright pages before the Contents are front matter too.
  expect(
    toc(book("img", null, null, "Contents", null, null)).map((c) => c.first),
  ).toEqual([5, 6]);
});

test("front matter is known by how its heading starts", () => {
  const front = book(
    "Copyright Page",
    "Epigraph",
    "Half Title",
    "Title",
    "Map",
    "Cast of  Characters",
    "One",
    "Two",
  );
  expect(toc(front).map((c) => c.title)).toEqual(["One", "Two"]);
});

test("front matter at the back doesn't cut the chapters before it", () => {
  const titles = (...items: (string | null)[]) =>
    toc(book(...items)).map((c) => c.title);
  expect(titles("img", "Title Page", null, null, null, "Copyright")).toEqual([
    "Chapter 1",
    "Chapter 2",
    "Chapter 3",
  ]);
  expect(titles("Dedication", null, null, null, null, "Maps")).toEqual([
    "Chapter 1",
    "Chapter 2",
    "Chapter 3",
    "Chapter 4",
    "Maps",
  ]);
});

test("a chapter named like front matter is still a chapter", () => {
  const titles = (...items: (string | null)[]) =>
    toc(book(...items)).map((c) => c.title);
  expect(
    titles(
      "Copyright",
      "One",
      "Cover Story",
      "Maps and Legends",
      "Praise Be",
      "Contents of the Heart",
      "Title Fight",
      "Dedication",
    ),
  ).toEqual([
    "One",
    "Cover Story",
    "Maps and Legends",
    "Praise Be",
    "Contents of the Heart",
    "Title Fight",
    "Dedication",
  ]);
  expect(titles("Cover Story", null, "Two")).toEqual(["Cover Story", "Two"]);
});

test("a few headings among untitled chapters don't swallow or drop them", () => {
  const untitled = Array<null>(5).fill(null);
  expect(toc(book("Prologue", ...untitled)).map((c) => c.title)).toEqual([
    "Prologue",
    "Chapter 1",
    "Chapter 2",
    "Chapter 3",
    "Chapter 4",
    "Chapter 5",
  ]);
  expect(toc(book(...untitled, "Acknowledgements")).at(-2)?.title).toBe(
    "Chapter 5",
  );
});

test("front matter that isn't synced doesn't stop the synced count", () => {
  // The cover, title page and Contents aren't in the audio.
  const list = chapters(headed, mapOf(headed, [0, 1, 2, 3]));
  expect(list.map((c) => c.state)).toEqual(["anchored", "anchored"]);
  expect(syncedThrough(list)).toEqual({ through: 2, of: 2 });
});

test("the synced count is of the narrated chapters only", () => {
  // A character list the front-matter rule doesn't know, two chapters, and the notes:
  // none of the list and notes is in the audio.
  const b = book("The Characters", "One", "Two", "Notes");
  const list = chapters(b, mapOf(b, [0, 1, 6, 7]));
  expect(list.map((c) => c.narrated)).toEqual([false, true, true, false]);
  expect(syncedThrough(list)).toEqual({ through: 2, of: 2 });
  // "Two" failed to sync: between narrated chapters, it's narrated too, so a gap.
  const three = book("One", "Two", "Three");
  const failed = chapters(three, mapOf(three, [2, 3]));
  expect(syncedThrough(failed)).toEqual({ through: 1, of: 3 });
});

test("the notes' sections are nested in Notes, up to the next back matter", () => {
  const list = toc(
    book("One", "Two", "Notes", "Chapter 1", "Chapter 2", "Index"),
  );
  expect(list.map((c) => [c.title, c.nested ?? false])).toEqual([
    ["One", false],
    ["Two", false],
    ["Notes", false],
    ["Chapter 1", true],
    ["Chapter 2", true],
    ["Index", false],
  ]);
  const nested = (notes: string) =>
    toc(book("One", notes, "Chapter 1")).map((c) => c.nested ?? false);
  for (const notes of ["Endnotes", "Notes and Sources", "Reference Notes"])
    expect(nested(notes)).toEqual([false, false, true]);
  // A chapter that only mentions notes isn't the notes.
  expect(nested("Notes from Underground")).toEqual([false, false, false]);
});

test("each chapter takes its blocks' most common sync state", () => {
  expect(chapters(content, map).map((c) => [c.title, c.state])).toEqual([
    ["I. The River Bank", "anchored"],
    ["II. The Open Road", "guessed"],
    // Three sure blocks and three not synced: a tie counts as not synced.
    ["III. The Wild Wood", "unresolved"],
  ]);
  const empty = { blocks: [], anchors: [] };
  expect(chapters(content.slice(0, 1), empty)[0]?.state).toBe("unresolved");
  expect(chapters(content, null).map((c) => c.state)).toEqual([
    undefined,
    undefined,
    undefined,
  ]);
  expect(
    syncedThrough([
      { title: "1", first: 0, last: 0, state: "anchored", narrated: true },
      { title: "2", first: 1, last: 1, state: "unresolved", narrated: true },
      { title: "3", first: 2, last: 2, state: "anchored", narrated: true },
    ]),
  ).toEqual({ through: 1, of: 3 });
});

test("the place names the chapter, and times what's left of all of it", () => {
  const m = mapOf(headed);
  // In Introduction's first file: left until CHAPTER 1 (block 7), not until its second file.
  expect(placeOf(headed, m, [], 4, 4 * 60_000, 10 * 60_000)).toEqual({
    chapter: "Introduction",
    chapterLeftMs: 3 * 60_000,
  });
  // An untitled item of a book without headings is named as the list names it.
  const plain = book(null, null);
  expect(placeOf(plain, mapOf(plain), [], 1, 0, 0).chapter).toBe("Chapter 2");
  expect(placeOf(headed, null, [], 4, 0, 0)).toEqual({
    chapter: "Introduction",
    chapterLeftMs: null,
  });
  // In the front matter: no chapter, so no time left in one ("less than a minute").
  expect(placeOf(headed, m, [], 1, 60_000, 10 * 60_000)).toEqual({
    chapter: null,
    chapterLeftMs: null,
  });
});

test("an audiobook alone is placed by its own chapters", () => {
  const audio = [
    { title: "Opening", startMs: 0 },
    { title: "Two", startMs: 600_000 },
  ];
  expect(placeOf([], null, audio, 0, 660_000, 1_800_000)).toEqual({
    chapter: "Two",
    chapterLeftMs: 1_140_000,
  });
  expect(placeOf([], null, [], 0, 0, 1_800_000)).toEqual({
    chapter: null,
    chapterLeftMs: 1_800_000,
  });
});

test("a place in words", () => {
  expect(placeWords({ chapter: "I. Rats", chapterLeftMs: 720_000 })).toBe(
    "I. Rats · about 12 min left in the chapter",
  );
  expect(placeWords({ chapter: null, chapterLeftMs: 1_800_000 })).toBe(
    "about 30 min left",
  );
  expect(placeWords({ chapter: "I. Rats", chapterLeftMs: null })).toBe(
    "I. Rats",
  );
  expect(placeWords({ chapter: null, chapterLeftMs: null })).toBe("Started");
});
