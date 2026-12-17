// What the library shows, as pure functions of its books (docs/ux.md, "Design push decisions").
import type { LibraryBook } from "./client";

/** Opened, and not finished. */
const reading = (b: LibraryBook): b is LibraryBook & { openedAt: number } =>
  b.openedAt != null && b.finishedAt == null;

/** The book opened last of those `keep` lets through. */
function lastOpened(books: LibraryBook[], keep: (b: LibraryBook) => boolean) {
  let last: LibraryBook | undefined;
  for (const b of books)
    if (b.openedAt != null && keep(b) && b.openedAt > (last?.openedAt ?? -1))
      last = b;
  return last;
}

/** The book to pick up: the unfinished one opened last; none before any book is opened. */
export const continueBook = (books: LibraryBook[]) =>
  lastOpened(books, reading);

/**
 * Up next (#72): the book opened last is finished and the library has the next number in
 * its series ("2.5" or "3" after "2", not "4"), not yet finished; `after` is the finished one.
 */
export function upNext(books: LibraryBook[]) {
  const done = lastOpened(books, () => true);
  if (done?.finishedAt == null) return;
  const own = inSeries(books, done);
  // The first with a higher number: another copy of this one ("Dune #2" twice) isn't next.
  const next = own.find((b) => num(b) > num(done));
  if (next && next.finishedAt == null && num(next) <= Math.floor(num(done)) + 1)
    return { book: next, after: done };
}

/** Which formats a book has: one format is a complete book (ux.md). */
export function formats(b: LibraryBook) {
  return {
    ebook: b.status !== "audiobookOnly",
    audiobook: b.status !== "ebookOnly",
  };
}

/**
 * Paths from the folder they share (the library folder, or one inside it), so a review
 * shows "ebooks/Mark Forsyth/The Etymologicon.epub", not the server's whole path.
 */
export function shortPaths(paths: string[]) {
  const parts = paths.map((p) => p.split("/"));
  const [head = []] = parts;
  let n = 0;
  // Folders only: a path's last part is its file (or an audiobook's folder).
  while (
    n < head.length - 1 &&
    parts.every((p) => n < p.length - 1 && p[n] === head[n])
  )
    n++;
  return parts.map((p) => p.slice(n).join("/"));
}

/** The progress bar on a cover: none before the book is opened, full once it's finished. */
export const coverProgress = (b: LibraryBook) =>
  b.finishedAt != null ? 100 : b.openedAt == null ? undefined : b.progress;

export const FILTERS = {
  reading: {
    label: "Reading",
    empty: "You aren't partway through any book.",
    keep: reading,
  },
  finished: {
    label: "Finished",
    empty: "You haven't finished a book yet.",
    keep: (b: LibraryBook) => b.finishedAt != null,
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
const byAuthor = byText("author");
/** The book's number in its series; NaN when it has none or it isn't a number. */
const num = (b: LibraryBook) =>
  /^\d+(\.\d+)?$/.test(b.seriesNumber?.trim() ?? "")
    ? Number(b.seriesNumber)
    : Number.NaN;
const unnumbered = (b: LibraryBook) => Number(Number.isNaN(num(b)));
/**
 * Which series: its name and author, so two authors' "Foundation" stay apart. Books in no
 * series come after those in one.
 */
const bySeriesKey = (a: LibraryBook, b: LibraryBook) =>
  Number(!a.series) - Number(!b.series) ||
  (a.series && b.series ? compare(a.series, b.series) || byAuthor(a, b) : 0);
/**
 * Series, then number ("2" < "2.5" < "10"), then title: books without a number after the
 * numbered ones, and books in no series after those in one.
 */
const bySeries = (a: LibraryBook, b: LibraryBook) =>
  bySeriesKey(a, b) ||
  unnumbered(a) - unnumbered(b) ||
  num(a) - num(b) ||
  byTitle(a, b);

/** "Dune #2", "Dune" without a number; none outside a series. */
export const seriesLabel = (b: LibraryBook) =>
  b.series
    ? `${b.series}${b.seriesNumber?.trim() ? ` #${b.seriesNumber.trim()}` : ""}`
    : undefined;

/** The library's books in `book`'s series, in order (itself included); none outside one. */
const inSeries = (books: LibraryBook[], book: LibraryBook) =>
  book.series ? books.filter((b) => !bySeriesKey(b, book)).sort(bySeries) : [];

/**
 * The book page's "In this series": the books owned, in order, and the numbers between
 * them the library lacks, as a run ([3, 4] for "#3–4 not in library").
 */
export function seriesRow(books: LibraryBook[], book: LibraryBook) {
  const row: (LibraryBook | [number, number])[] = [];
  let want = 1;
  for (const b of inSeries(books, book)) {
    const n = num(b);
    if (want < n) row.push([want, Math.ceil(n) - 1]);
    if (n >= want) want = Math.floor(n) + 1;
    row.push(b);
  }
  return row;
}

const SUFFIX = /^(jr|sr|i{2,3}|iv)\.?$/i;
/**
 * The first author's surname: from the book's own sort key ("Le Guin, Ursula K."), else
 * their last word, not a Jr. ("Forsyth, Mark" comes as "Mark Forsyth"; "Stephen Fry, David
 * Mitchell" and "A & B" go by the first).
 */
function surname(b: LibraryBook) {
  if (b.authorSort) return b.authorSort.split(",")[0]?.trim() ?? "";
  const first = b.author.split(/[,;&]/)[0] ?? "";
  const words = first.trim().split(/\s+/);
  while (words.length > 1 && SUFFIX.test(words.at(-1) ?? "")) words.pop();
  return words.at(-1) ?? "";
}

export const SORTS = {
  recent: {
    label: "Recent",
    // Opened books newest first, then the rest by title.
    compare: (a: LibraryBook, b: LibraryBook) =>
      (b.openedAt ?? -1) - (a.openedAt ?? -1) || byTitle(a, b),
  },
  title: { label: "Title", compare: byTitle },
  added: {
    label: "Added",
    compare: (a: LibraryBook, b: LibraryBook) =>
      (b.addedAt ?? 0) - (a.addedAt ?? 0) || byTitle(a, b),
  },
  author: {
    label: "Author",
    compare: (a: LibraryBook, b: LibraryBook) =>
      compare(surname(a), surname(b)) || byAuthor(a, b) || bySeries(a, b),
  },
  series: { label: "Series", compare: bySeries },
};
export type Sort = keyof typeof SORTS;

/** Letters that don't decompose into a base letter and an accent, and curly apostrophes. */
const PLAIN: Record<string, string> = {
  ł: "l",
  ø: "o",
  æ: "ae",
  œ: "oe",
  ß: "ss",
  đ: "d",
  ð: "d",
  þ: "th",
  ı: "i",
  "’": "'",
  "‘": "'",
};
/** Case and accents aside: "emile" finds "Émile", "lodz" "Łódź", "ender's" "Ender’s". */
const fold = (s: string) =>
  s
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[łøæœßđðþı’‘]/g, (c) => PLAIN[c] ?? c);

/** What a search looks in. */
const searched = (b: LibraryBook) => [
  b.title,
  b.author,
  b.narrator ?? "",
  b.series ?? "",
];

/**
 * The books to show: searched, filtered and sorted. A book matches when every word of the
 * search is in its title, author, narrator or series, in any order.
 */
export function shelf(
  books: LibraryBook[],
  filter: Filter | "",
  sort: Sort,
  search = "",
) {
  const keep = filter ? FILTERS[filter].keep : () => true;
  const words = fold(search).split(/\s+/).filter(Boolean);
  const found = (b: LibraryBook) => {
    const text = fold(searched(b).join(" "));
    return words.every((w) => text.includes(w));
  };
  return books
    .filter((b) => keep(b) && (!words.length || found(b)))
    .sort(SORTS[sort].compare);
}
