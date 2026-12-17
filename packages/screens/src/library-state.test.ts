import { expect, test } from "bun:test";
import type { LibraryBook } from "./client";
import {
  continueBook,
  coverProgress,
  seriesLabel,
  seriesRow,
  shelf,
  shortPaths,
  upNext,
} from "./library-state";

const book = (id: string, b: Partial<LibraryBook> = {}): LibraryBook => ({
  id,
  title: id,
  author: "A",
  progress: 0,
  status: "ready",
  sync: 0,
  chapters: [],
  match: { state: "confident", reasons: [], sources: [] },
  addedAt: 0,
  timesFinished: 0,
  ...b,
});

test("Continue is the book opened last, not the first in the list", () => {
  const books = [
    book("never"),
    book("older", { openedAt: 10 }),
    book("newest", { openedAt: 30 }),
    book("old", { openedAt: 20 }),
  ];
  expect(continueBook(books)?.id).toBe("newest");
  expect(continueBook([book("never")])).toBeUndefined();
});

test("a finished book leaves Continue and Reading, and is under Finished", () => {
  const books = [
    book("reading", { openedAt: 10, progress: 40 }),
    book("done", { openedAt: 30, progress: 60, finishedAt: 31 }),
    book("marked", { finishedAt: 5 }),
  ];
  expect(continueBook(books)?.id).toBe("reading");
  const ids = (f: "reading" | "finished") =>
    shelf(books, f, "title").map((b) => b.id);
  expect(ids("reading")).toEqual(["reading"]);
  expect(ids("finished")).toEqual(["done", "marked"]);
});

test("a cover's bar: none before the book is opened, even at 0%", () => {
  expect(coverProgress(book("a"))).toBeUndefined();
  expect(coverProgress(book("a", { openedAt: 1 }))).toBe(0);
  expect(coverProgress(book("a", { openedAt: 1, finishedAt: 2 }))).toBe(100);
});

test("filters by format, reading and review; Recent puts opened books first", () => {
  const books = [
    book("b-audio", { status: "audiobookOnly" }),
    book("a-ebook", { status: "ebookOnly", openedAt: 1, progress: 40 }),
    book("c-done", { openedAt: 2, progress: 100, finishedAt: 3 }),
    book("d-review", {
      match: { state: "needsReview", reasons: [], sources: [] },
    }),
  ];
  const ids = (
    f: Parameters<typeof shelf>[1],
    s: Parameters<typeof shelf>[2],
  ) => shelf(books, f, s).map((b) => b.id);
  expect(ids("ebook", "title")).toEqual(["a-ebook", "c-done", "d-review"]);
  expect(ids("audiobook", "title")).toEqual(["b-audio", "c-done", "d-review"]);
  expect(ids("reading", "title")).toEqual(["a-ebook"]);
  expect(ids("needsReview", "title")).toEqual(["d-review"]);
  expect(ids("", "recent")).toEqual([
    "c-done",
    "a-ebook",
    "b-audio",
    "d-review",
  ]);
});

test("Added puts the newest books first", () => {
  const books = [
    book("old", { addedAt: 1 }),
    book("b-new", { addedAt: 3 }),
    book("a-new", { addedAt: 3 }),
    book("mid", { addedAt: 2 }),
  ];
  expect(shelf(books, "", "added").map((b) => b.id)).toEqual([
    "a-new",
    "b-new",
    "mid",
    "old",
  ]);
});

test("search finds every word in the title, author, narrator or series, with the filter and sort", () => {
  const books = [
    book("The Etymologicon", {
      author: "Mark Forsyth",
      status: "ebookOnly",
      addedAt: 1,
    }),
    book("The Elements of Eloquence", {
      author: "Mark Forsyth",
      status: "ebookOnly",
      addedAt: 2,
    }),
    book("Émile", { author: "Rousseau", status: "audiobookOnly" }),
    book("Mythos", { author: "Stephen Fry" }),
    book("Łódź Diaries", { author: "A" }),
    book("Ender’s Game", { author: "Orson Scott Card" }),
    book("Project Hail Mary", { author: "Andy Weir", narrator: "Ray Porter" }),
    book("The Final Empire", { author: "B", series: "Mistborn" }),
  ];
  const ids = (search: string, filter: Parameters<typeof shelf>[1] = "") =>
    shelf(books, filter, "added", search).map((b) => b.id);
  expect(ids("forsyth")).toEqual([
    "The Elements of Eloquence",
    "The Etymologicon",
  ]);
  expect(ids("  ETYM  forsyth ")).toEqual(["The Etymologicon"]);
  expect(ids("emile")).toEqual(["Émile"]);
  expect(ids("lodz")).toEqual(["Łódź Diaries"]);
  expect(ids("ender's")).toEqual(["Ender’s Game"]);
  expect(ids("forsyth", "audiobook")).toEqual([]);
  expect(ids("fry mark")).toEqual([]);
  expect(ids("porter")).toEqual(["Project Hail Mary"]);
  expect(ids("mistborn empire")).toEqual(["The Final Empire"]);
  expect(ids("")).toHaveLength(8);
});

test("Author sorts by surname, then by title", () => {
  const books = [
    book("Leonardo", { author: "Walter Isaacson" }),
    book("Unruly", { author: "David Mitchell" }),
    book("Mythos", { author: "Stephen Fry" }),
    book("Etymologicon", { author: "Mark Forsyth" }),
    book("Eloquence", { author: "Mark Forsyth" }),
  ];
  expect(shelf(books, "", "author").map((b) => b.id)).toEqual([
    "Eloquence",
    "Etymologicon",
    "Mythos",
    "Leonardo",
    "Unruly",
  ]);
});

test("Author sorts by the first author's surname, not a Jr. or a second author", () => {
  const books = [
    book("Carrie", { author: "Stephen King Jr." }),
    book("The Trial", { author: "Franz Kafka" }),
    book("Good Omens", { author: "Terry Pratchett & Neil Gaiman" }),
    book("Tales", { author: "Stephen Fry, David Mitchell" }),
    book("Avengers", { author: "Marvel, Inc." }),
  ];
  expect(shelf(books, "", "author").map((b) => b.id)).toEqual([
    "Tales",
    "The Trial",
    "Carrie",
    "Avengers",
    "Good Omens",
  ]);
});

test("Author sorts by the book's own sort key when it has one", () => {
  const books = [
    book("Earthsea", {
      author: "Ursula K. Le Guin",
      authorSort: "Le Guin, Ursula K.",
    }),
    book("Hamlet", {
      author: "Folger Shakespeare Library",
      authorSort: "Folger Shakespeare Library",
    }),
    book("Mythos", { author: "Stephen Fry" }),
    book("Heroes", { author: "Stephen Fry", authorSort: "Fry, Stephen" }),
    book("Unruly", { author: "David Mitchell" }),
    book("Love", {
      author: "García Márquez, Gabriel José",
      authorSort: "García Márquez, Gabriel José",
    }),
    book("Tales", { author: "Stephen Fry, David Mitchell" }),
  ];
  // One surname sorts together, by title, with a key or without.
  expect(shelf(books, "", "author").map((b) => b.id)).toEqual([
    "Hamlet",
    "Heroes",
    "Mythos",
    "Tales",
    "Love",
    "Earthsea",
    "Unruly",
  ]);
});

test("review paths start at the folder the copies share", () => {
  expect(
    shortPaths([
      "/Volumes/data/books/ebooks/Mark Forsyth/Eloquence.epub",
      "/Volumes/data/books/audiobooks/Mark Forsyth/Eloquence",
    ]),
  ).toEqual([
    "ebooks/Mark Forsyth/Eloquence.epub",
    "audiobooks/Mark Forsyth/Eloquence",
  ]);
  expect(shortPaths(["/b/Emma.epub", "/b/Emma (1).epub"])).toEqual([
    "Emma.epub",
    "Emma (1).epub",
  ]);
  expect(shortPaths([])).toEqual([]);
});

const dune = (
  id: string,
  seriesNumber?: string,
  b: Partial<LibraryBook> = {},
) => book(id, { series: "Dune", seriesNumber, ...b });

test("Series sorts by series, then number as a number, then title; the rest after", () => {
  const books = [
    book("Alone"),
    dune("Dune 10", "10"),
    dune("Dune 2", "2"),
    dune("Appendix"),
    dune("Dune 2.5", "2.5"),
    dune("Dune 3", "3"),
    dune("Atlas", "II"),
    book("Anthem", { series: "anthem", seriesNumber: "1" }),
  ];
  expect(shelf(books, "", "series").map((b) => b.id)).toEqual([
    "Anthem",
    "Dune 2",
    "Dune 2.5",
    "Dune 3",
    "Dune 10",
    "Appendix",
    "Atlas",
    "Alone",
  ]);
});

test("Author orders each author's books by series and number", () => {
  const books = [
    dune("Children of Dune", "3", { author: "Frank Herbert" }),
    book("Alone", { author: "Frank Herbert" }),
    dune("Dune Messiah", "2", { author: "Frank Herbert" }),
    book("Beyond", { author: "Brian Herbert" }),
  ];
  expect(shelf(books, "", "author").map((b) => b.id)).toEqual([
    "Beyond",
    "Dune Messiah",
    "Children of Dune",
    "Alone",
  ]);
});

test("a series label with its number, without one, and none outside a series", () => {
  expect(seriesLabel(dune("a", "2"))).toBe("Dune #2");
  expect(seriesLabel(dune("a"))).toBe("Dune");
  expect(seriesLabel(dune("a", " "))).toBe("Dune");
  expect(seriesLabel(book("a"))).toBeUndefined();
});

test("In this series: the books owned in order, and the runs of numbers missing", () => {
  const own = [
    dune("d2", "2"),
    dune("d6", "6"),
    dune("d2.5", "2.5"),
    dune("d3", "3"),
    dune("dx"),
    book("other", { series: "Mistborn", seriesNumber: "1" }),
  ];
  const row = seriesRow(own, own[0] as LibraryBook).map((x) =>
    Array.isArray(x) ? x : x.id,
  );
  expect(row).toEqual([[1, 1], "d2", "d2.5", "d3", [4, 5], "d6", "dx"]);
  expect(seriesRow([dune("d", "2.5")], dune("d", "2.5"))[0]).toEqual([1, 2]);
  expect(seriesRow(own, book("alone"))).toEqual([]);
});

test("Up next: the next number after a finished book, with the format used last", () => {
  const done = dune("d2", "2", { openedAt: 9, finishedAt: 9, mode: "listen" });
  const reading = book("reading", { openedAt: 5 });
  const next = (...books: LibraryBook[]) => {
    const up = upNext([reading, done, ...books]);
    return up && [up.book.id, up.after.mode];
  };
  expect(next(dune("d3", "3"), dune("d1", "1"))).toEqual(["d3", "listen"]);
  expect(next(dune("d2.5", "2.5"), dune("d3", "3"))).toEqual([
    "d2.5",
    "listen",
  ]);
  // #3 after #2.5.
  expect(
    upNext([
      dune("d2.5", "2.5", { openedAt: 9, finishedAt: 9 }),
      dune("d3", "3"),
      dune("d2", "2"),
    ])?.book.id,
  ).toBe("d3");
  // #3 isn't in the library, so #4 isn't next; nor is one finished, or one without a number.
  expect(next(dune("d4", "4"))).toBeUndefined();
  expect(next(dune("d3", "3", { finishedAt: 1 }))).toBeUndefined();
  expect(next(dune("dx"))).toBeUndefined();
  // Not finished, or not the book opened last: Continue as before.
  expect(
    upNext([reading, { ...done, finishedAt: null }, dune("d3", "3")]),
  ).toBeUndefined();
  expect(
    upNext([{ ...reading, openedAt: 10 }, done, dune("d3", "3")]),
  ).toBeUndefined();
});

test("a series is its name and author: two authors' Foundation stay apart", () => {
  const asimov = (id: string, n: string, b: Partial<LibraryBook> = {}) =>
    book(id, {
      author: "Isaac Asimov",
      series: "Foundation",
      seriesNumber: n,
      ...b,
    });
  const a1 = asimov("a1", "1", { openedAt: 9, finishedAt: 9 });
  const other = book("o1", {
    author: "B. Other",
    series: "Foundation",
    seriesNumber: "1",
  });
  const books = [other, asimov("a2", "2"), a1];
  expect(upNext(books)?.book.id).toBe("a2");
  expect(
    seriesRow(books, a1).map((x) => (Array.isArray(x) ? x : x.id)),
  ).toEqual(["a1", "a2"]);
  expect(shelf(books, "", "series").map((b) => b.id)).toEqual([
    "o1",
    "a1",
    "a2",
  ]);
});

test("Up next skips another copy with the same number", () => {
  const done = dune("d2 audiobook", "2", { openedAt: 9, finishedAt: 9 });
  expect(upNext([done, dune("d2 ebook", "2")])).toBeUndefined();
  expect(upNext([done, dune("d2 ebook", "2"), dune("d3", "3")])?.book.id).toBe(
    "d3",
  );
});

test("a series number is digits, with a decimal part: anything else is none", () => {
  const books = ["2", " ", "0x10", "Infinity", "1e3", "-1"].map((n) =>
    dune(`n${n}`, n),
  );
  // Only "2" is numbered: no "#3–Infinity not in library", no run up to 16 or 1000.
  expect(
    seriesRow(books, books[0] as LibraryBook).map((x) =>
      Array.isArray(x) ? x : x.id,
    ),
  ).toEqual([[1, 1], "n2", "n ", "n-1", "n0x10", "n1e3", "nInfinity"]);
});
