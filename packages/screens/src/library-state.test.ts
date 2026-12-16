import { expect, test } from "bun:test";
import type { LibraryBook } from "./client";
import {
  continueBook,
  coverProgress,
  shelf,
  shortPaths,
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
