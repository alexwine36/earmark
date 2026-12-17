import { expect, test } from "bun:test";
import type { State } from "@repo/bindings";
import { chapterTitle, toc } from "./book-state";
import { abridged, chapters, placeOf, placeWords, syncOf } from "./chapters";
import type { BlockMap, ContentBlock } from "./client";
import { mockBook } from "./mock-client";
import { minutes } from "./player";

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

const HOUR = 3_600_000;

test("front matter that isn't synced doesn't count against the share", () => {
  // The cover, title page and Contents aren't in the audio.
  const list = chapters(headed, mapOf(headed, [0, 1, 2, 3]));
  expect(list.map((c) => c.state)).toEqual(["anchored", "anchored"]);
  expect(syncOf(list, 3 * HOUR).line).toBe("Fully synced (3 h)");
});

test("sync is a share of the narrated text, the bar's", () => {
  const three = book("One", "Two", "Three");
  // An unsynced first chapter: its real share, not "chapter 0".
  const first = syncOf(chapters(three, mapOf(three, [0, 1])), 3 * HOUR);
  expect(first.line).toBe("About 67% synced (2 h of 3 h)");
  // The bar draws the same share: each chapter as long as its text.
  expect(first.bar).toEqual([
    { state: "unresolved", size: 2 },
    { state: "anchored", size: 2 },
    { state: "anchored", size: 2 },
  ]);
  expect(syncOf(chapters(three, mapOf(three, [0, 1])), 2.5 * HOUR).line).toBe(
    "About 67% synced (1 h 40 min of 2 h 30 min)",
  );
  // Without an audio length, the share alone.
  expect(syncOf(chapters(three, mapOf(three, [0, 1])), 0).line).toBe(
    "About 67% synced",
  );
  // Ten one-page sections unsynced beside a long chapter barely move it.
  const long = book("Long", ...Array(10).fill("Permissions"));
  long.splice(
    1,
    0,
    ...Array.from({ length: 200 }, (_, n) => ({
      id: `0:p${n}`,
      spine: 0,
      kind: "paragraph" as const,
      text: "Text.",
    })),
  );
  const tiny = Array.from({ length: 20 }, (_, n) => 202 + n);
  expect(syncOf(chapters(long, mapOf(long, tiny)), 0).line).toBe(
    "About 91% synced",
  );
});

test("a chapter mostly synced, closely or surely, is synced", () => {
  const one = book("One");
  one.push(
    ...Array.from({ length: 98 }, (_, n) => ({
      id: `0:p${n}`,
      spine: 0,
      kind: "paragraph" as const,
      text: "Text.",
    })),
  );
  const state = (n: number): State =>
    n < 35 ? "anchored" : n < 65 ? "guessed" : "unresolved";
  const map: BlockMap = {
    blocks: one.map((b, n) => ({ id: b.id, state: state(n), startMs: null })),
    anchors: [],
  };
  // 35 anchored and 30 guessed outweigh 35 unresolved; of those, anchored wins.
  expect(chapters(one, map)[0]?.state).toBe("anchored");
});

test("the share rounds without claiming all or nothing", () => {
  const of = (done: number, all: number, totalMs: number) =>
    syncOf(
      [
        { title: "A", first: 0, last: done - 1, state: "anchored" },
        { title: "B", first: done, last: all - 1, state: "unresolved" },
      ],
      totalMs,
    ).line;
  expect(of(1, 1000, 0)).toBe("About 1% synced");
  expect(of(999, 1000, 0)).toBe("About 99% synced");
  // No "(8 min of 8 min)": the time is left out when it rounds to the whole.
  expect(of(97, 100, 8 * 60_000)).toBe("About 97% synced");
});

test("times of an hour or more read in hours", () => {
  expect(minutes(2 * HOUR)).toBe("2 h");
  expect(minutes(59.6 * 60_000)).toBe("1 h");
  expect(minutes(75 * 60_000)).toBe("1 h 15 min");
});

test("a contents page under another name is front matter", () => {
  // What If?: its contents page is headed "Questions", each entry a link to its chapter.
  const b = book("Questions", "Disclaimer", "Global Windstorm");
  b.splice(
    2,
    0,
    ...["Disclaimer", "Global Windstorm"].map((text, n) => ({
      id: `0:link${n}`,
      spine: 0,
      kind: "paragraph" as const,
      text,
      link: ["1:2", "2:4"][n],
    })),
  );
  const list = chapters(b, mapOf(b, [0, 1, 2, 3]));
  expect(list.map((c) => c.title)).toEqual(["Disclaimer", "Global Windstorm"]);
  expect(syncOf(list, 0).line).toBe("Fully synced");
  // Unlinked, it stays a chapter.
  expect(toc(book("Questions", "Disclaimer"))[0]?.title).toBe("Questions");
  // The same with the book's own table of contents, nested or flat: its Questions entry is
  // front matter, so the chapters inside it are listed, not nested.
  for (const depth of [0, 1]) {
    const own = withNav(
      b.map((x) => ({ ...x })),
      [0, "Questions"],
      [4, "Disclaimer", depth],
      [6, "Global Windstorm", depth],
    );
    const ownList = chapters(own, mapOf(own, [0, 1, 2, 3]));
    expect(ownList).toEqual(list);
  }
});

test("a part's opener listing its chapters is a chapter, the book's contents isn't", () => {
  /** Headed items, each listing (as links) the ones at the indexes `lists` gives it. */
  const linked = (items: string[], lists: Record<number, number[]>) => {
    const b = book(...items);
    const heading = (k: number) => b.find((x) => x.spine === k)?.id;
    return b.flatMap((x) =>
      x.kind === "heading" && lists[x.spine]
        ? [
            x,
            ...(lists[x.spine] ?? []).map((k) => ({
              ...x,
              id: `${x.id}:${k}`,
              kind: "paragraph" as const,
              link: heading(k),
            })),
          ]
        : [x],
    );
  };
  const titles = (items: string[], lists: Record<number, number[]>) =>
    toc(linked(items, lists)).map((c) => c.title);
  // Each opener links only to its own part's chapters, whatever it's called.
  for (const part of ["Volume I", "Act One", "Teil 1", "The Shire"])
    expect(
      titles([part, "1", "2", "Second", "3", "4", "5", "6"], {
        0: [1, 2],
        3: [4, 5, 6, 7],
      })[0],
    ).toBe(part);
  // A contents page reaching past the next part's opener, or into the last quarter of the
  // book, is front matter.
  const parts = ["Overview", "First", "1", "2", "Second", "3", "4", "5", "6"];
  expect(titles(parts, { 0: [2, 5], 1: [2, 3], 4: [5, 6] })[0]).toBe("First");
  expect(titles(parts, { 0: [7, 8] })[0]).toBe("First");
});

test("the share is of the narrated chapters, known by name", () => {
  // The cast, two chapters, the notes and a section of them: none but the chapters is
  // in the audio, and only they are in the bar.
  const b = book("Main Characters", "One", "Two", "Notes", "Chapter 1");
  const sync = syncOf(chapters(b, mapOf(b, [0, 1, 6, 7, 8, 9])), HOUR);
  expect(sync).toEqual({
    bar: [
      { state: "anchored", size: 2 },
      { state: "anchored", size: 2 },
    ],
    line: "Fully synced (1 h)",
    note: "Notes and sources aren't narrated, so they aren't counted.",
  });
  // One stray time in the cast doesn't make it narrated: it's not counted by its name.
  expect(syncOf(chapters(b, mapOf(b, [1, 6, 7, 8, 9])), HOUR).line).toBe(
    "Fully synced (1 h)",
  );
  // No notes: nothing to explain.
  const three = book("One", "Two", "Three");
  expect(syncOf(chapters(three, mapOf(three, [0])), 0).note).toBeUndefined();
});

test("a book with nothing synced isn't synced yet", () => {
  const b = book("One", "Two", "Notes");
  // No match: the map has every block unsynced.
  expect(syncOf(chapters(b, mapOf(b, [0, 1, 2, 3, 4, 5])), HOUR).line).toBe(
    "Not synced yet",
  );
  expect(syncOf(chapters(b, null), HOUR).line).toBe("Not synced yet");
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
  const nested = (...titles: string[]) =>
    toc(book(...titles)).map((c) => c.nested ?? false);
  for (const notes of [
    "Endnotes",
    "Notes and Sources",
    "Reference Notes",
    "Source Notes",
    "A Note on Sources",
  ])
    expect(nested("One", notes, "Chapter 1")).toEqual([false, false, true]);
  // Back matter before the notes doesn't stop them.
  expect(nested("One", "Acknowledgments", "Notes", "Part 1")).toEqual([
    false,
    false,
    false,
    true,
  ]);
  // A chapter that only mentions notes isn't the notes.
  expect(nested("One", "Notes from Underground", "Chapter 1")).toEqual([
    false,
    false,
    false,
  ]);
});

/** Gives `blocks` the book's own table of contents: [block index, title, depth]. */
function withNav(
  blocks: ContentBlock[],
  ...entries: [number, string, number?][]
) {
  for (const [i, title, depth = 0] of entries)
    (blocks[i] as ContentBlock).nav = { title, depth };
  return blocks;
}

test("a table of contents, flat, nested or none, leaves the notes out of the sync", () => {
  const notes = () =>
    book("One", "Two", "Notes", "Chapter 1", "Chapter 2", "Index");
  for (const b of [
    notes(),
    withNav(
      notes(),
      [0, "One"],
      [2, "Two"],
      [4, "Notes"],
      [6, "Chapter 1"],
      [8, "Chapter 2"],
      [10, "Index"],
    ),
    withNav(
      notes(),
      [0, "One"],
      [2, "Two"],
      [4, "Notes"],
      [6, "Chapter 1", 1],
      [8, "Chapter 2", 1],
      [10, "Index"],
    ),
    // Only the chapters listed: the notes after them are still the notes.
    withNav(notes(), [0, "One"], [2, "Two"]),
  ]) {
    expect(toc(b).map((c) => [c.title, c.nested ?? false])).toEqual([
      ["One", false],
      ["Two", false],
      ["Notes", false],
      ["Chapter 1", true],
      ["Chapter 2", true],
      ["Index", false],
    ]);
    expect(
      syncOf(chapters(b, mapOf(b, [4, 5, 6, 7, 8, 9, 10, 11])), HOUR).line,
    ).toBe("Fully synced (1 h)");
  }
});

test("a table of contents names chapters, and starts one partway through a file", () => {
  const untitled = withNav(book(null, null), [0, "Begin"], [1, "Two"]);
  expect(toc(untitled).map((c) => c.title)).toEqual(["Begin", "Two"]);
  // Prologue's file runs on into the next, untitled; the contents starts a chapter there.
  const b = withNav(book("Prologue", null), [0, "Prologue"], [2, "The Shire"]);
  expect(toc(b).map((c) => [c.title, c.first, c.last])).toEqual([
    ["Prologue", 0, 1],
    ["The Shire", 2, 2],
  ]);
  // One partway through the notes is the notes too.
  const notes = withNav(
    book("One", "Two", "Notes"),
    [0, "One"],
    [4, "Notes"],
    [5, "More notes"],
  );
  expect(toc(notes).map((c) => [c.title, !!c.unnarrated])).toEqual([
    ["One", false],
    ["Two", false],
    ["Notes", true],
    ["More notes", true],
  ]);
  // A part's chapters nest in it, and count.
  const part = withNav(
    book("Part One", "One", "Two"),
    [0, "Part One"],
    [2, "One", 1],
    [4, "Two", 1],
  );
  expect(toc(part).map((c) => c.nested ?? false)).toEqual([false, true, true]);
  expect(syncOf(chapters(part, mapOf(part, [4, 5])), 0).line).toBe(
    "About 67% synced",
  );
});

test("a chapter the contents splits keeps the sync of the whole", () => {
  // One chapter of ten blocks; the contents starts a "Coda" at its eighth.
  const long = () => {
    const b = book("One");
    for (let n = 0; n < 8; n++)
      b.push({ id: `0:p${n}`, spine: 0, kind: "paragraph", text: "Text." });
    return b;
  };
  for (const unsynced of [
    [7, 8, 9],
    [0, 1, 2, 3, 4, 5, 6],
  ]) {
    const plain = long();
    const split = withNav(long(), [0, "One"], [7, "Coda"]);
    expect(toc(split).map((c) => c.title)).toEqual(["One", "Coda"]);
    expect(syncOf(chapters(split, mapOf(split, unsynced)), HOUR)).toEqual(
      syncOf(chapters(plain, mapOf(plain, unsynced)), HOUR),
    );
  }
});

test("an entry is nested only inside a listed one", () => {
  // "Also by Me" is back matter, left out: what's inside it isn't inside Chapter 10.
  const b = withNav(
    book("Chapter 10", "Also by Me", "Book A"),
    [0, "Chapter 10"],
    [2, "Also by Me"],
    [4, "Book A", 1],
  );
  expect(toc(b).map((c) => [c.title, c.nested ?? false])).toEqual([
    ["Chapter 10", false],
    ["Book A", false],
  ]);
});

test("renamed by the contents, the notes still say they aren't counted", () => {
  const b = withNav(book("One", "Notes"), [2, "Endnotes and Further Reading"]);
  expect(toc(b).at(-1)?.title).toBe("Endnotes and Further Reading");
  expect(syncOf(chapters(b, mapOf(b)), HOUR).note).toBeDefined();
  // A name for where to start reading doesn't rename a chapter.
  const start = withNav(book("One", "Two"), [0, "Begin Reading"]);
  expect(toc(start).map((c) => c.title)).toEqual(["One", "Two"]);
});

test("a Notes heading mid-book, or a chapter named Notes, nests nothing", () => {
  const none = (...titles: string[]) =>
    toc(book(...titles)).every((c) => !c.nested);
  expect(none("One", "Notes", "Two")).toBe(true);
  expect(none("One", "Notes", "Two", "Notes", "Three")).toBe(true);
  expect(none("One", "Notes", "Chapter 5", "Two")).toBe(true);
  // A book without headings: its numbered chapters are its own, even after a Notes.
  expect(toc(book(null, "Notes", null, null)).every((c) => !c.nested)).toBe(
    true,
  );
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

test("an audiobook is abridged when the narrator skips much of the synced text", () => {
  // `n` synced blocks, the first `skips` of them skipped, and some never synced.
  const mapWith = (n: number, skips: number): BlockMap => ({
    blocks: [
      ...Array.from({ length: n }, (_, i) => ({
        id: `${i}`,
        state: "guessed" as const,
        startMs: i * 1000,
        skipped: i < skips || undefined,
      })),
      ...Array.from({ length: n }, (_, i) => ({
        id: `u${i}`,
        state: "unresolved" as const,
        startMs: null,
      })),
    ],
    anchors: [],
  });
  // A fifth of the synced blocks skipped is abridged, unsynced blocks aside; 7% isn't.
  expect(abridged(mapWith(100, 20))).toBe(true);
  expect(abridged(mapWith(100, 7))).toBe(false);
  // Maps from before `skipped`, and no map, say nothing.
  expect(abridged(mapWith(100, 0))).toBe(false);
  expect(abridged(null)).toBe(false);
});
