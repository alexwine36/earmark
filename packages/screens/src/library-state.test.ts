import { expect, test } from "bun:test";
import type { LibraryBook } from "./client";
import { continueBook, coverProgress, shelf } from "./library-state";

const book = (id: string, b: Partial<LibraryBook> = {}): LibraryBook => ({
  id,
  title: id,
  author: "A",
  progress: 0,
  status: "ready",
  sync: 0,
  chapters: [],
  match: { state: "confident", reasons: [], sources: [] },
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

test("a cover's bar: none before the book is opened, even at 0%", () => {
  expect(coverProgress(book("a"))).toBeUndefined();
  expect(coverProgress(book("a", { openedAt: 1 }))).toBe(0);
});

test("filters by format, reading and review; Recent puts opened books first", () => {
  const books = [
    book("b-audio", { status: "audiobookOnly" }),
    book("a-ebook", { status: "ebookOnly", openedAt: 1, progress: 40 }),
    book("c-done", { openedAt: 2, progress: 100 }),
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
