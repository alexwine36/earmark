// What the library shows, as pure functions of its books (docs/ux.md, "Design push decisions").
import type { LibraryBook } from "./client";

/** The book to pick up: the one opened last; none before any book is opened. */
export function continueBook(books: LibraryBook[]) {
  let last: LibraryBook | undefined;
  for (const b of books)
    if (b.openedAt != null && b.openedAt > (last?.openedAt ?? -1)) last = b;
  return last;
}

/** Which formats a book has: one format is a complete book (ux.md). */
export function formats(b: LibraryBook) {
  return {
    ebook: b.status !== "audiobookOnly",
    audiobook: b.status !== "ebookOnly",
  };
}

/** The progress bar on a cover: none before the book is opened. */
export const coverProgress = (b: LibraryBook) =>
  b.openedAt == null ? undefined : b.progress;

export const FILTERS = {
  reading: {
    label: "Reading",
    empty: "You aren't partway through any book.",
    keep: (b: LibraryBook) => b.openedAt != null && b.progress < 100,
  },
  ebook: {
    label: "Ebook",
    empty: "No ebooks.",
    keep: (b: LibraryBook) => formats(b).ebook,
  },
  audiobook: {
    label: "Audiobook",
    empty: "No audiobooks.",
    keep: (b: LibraryBook) => formats(b).audiobook,
  },
  needsReview: {
    label: "Needs review",
    empty: "No books need review.",
    keep: (b: LibraryBook) => b.match.state === "needsReview",
  },
};
export type Filter = keyof typeof FILTERS;

const { compare } = new Intl.Collator(undefined, { sensitivity: "base" });
const byText = (k: "title" | "author") => (a: LibraryBook, b: LibraryBook) =>
  compare(a[k], b[k]);
const byTitle = byText("title");

export const SORTS = {
  recent: {
    label: "Recent",
    // Opened books newest first, then the rest by title.
    compare: (a: LibraryBook, b: LibraryBook) =>
      (b.openedAt ?? -1) - (a.openedAt ?? -1) || byTitle(a, b),
  },
  title: { label: "Title", compare: byTitle },
  author: { label: "Author", compare: byText("author") },
};
export type Sort = keyof typeof SORTS;

/** The books to show, filtered and sorted. */
export function shelf(books: LibraryBook[], filter: Filter | "", sort: Sort) {
  const keep = filter ? FILTERS[filter].keep : () => true;
  return books.filter(keep).sort(SORTS[sort].compare);
}
