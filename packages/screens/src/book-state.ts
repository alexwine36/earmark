// What the book screen shows, as pure functions of the book, its map and where we are.
import type { Mode } from "@repo/bindings";
import type { BlockMap, BookDetail, ContentBlock, Position } from "./client";
import { listenStart, timedStep, timeOf } from "./sync";

/** Why Listen can't start from block `i`, in a line for the reader's notice row; or undefined. */
export function unavailable(
  book: BookDetail,
  blocks: ContentBlock[],
  map: BlockMap | null,
  i: number,
): { label: string; reason: string } | undefined {
  if (book.audioMs.length === 0)
    return {
      label: "no audio",
      reason:
        book.status === "ebookOnly"
          ? "This book has no audiobook."
          : "The server couldn't read this book's audio.",
    };
  if (!map)
    return {
      label: "not synced",
      reason: "Processing hasn't matched the audio to the text yet.",
    };
  if (listenStart(map, i)) return undefined;
  // Nothing at or before `i` is synced, so sync starts at the next block with a time.
  const next = timedStep(map, i, 1);
  const title = next > i && chapterTitle(blocks, next);
  return {
    label: "not synced here",
    reason: title
      ? `Audio sync starts at ${title}.`
      : "Audio sync doesn't reach this part of the book yet.",
  };
}

/** How far the narrator at `ms` is into block `i`, 0–1. */
export function through(map: BlockMap | null, i: number, ms: number) {
  if (!map) return 0;
  const start = timeOf(map, i);
  const next = timeOf(map, timedStep(map, i, 1));
  return Math.min(1, Math.max(0, (ms - start) / Math.max(1, next - start)));
}

const sentences = new Intl.Segmenter(undefined, { granularity: "sentence" });

/** The sentence `through` (0–1) of the way into `text`, at an even pace: the narrator's. */
export function sentenceAt(text: string, through: number) {
  let found = "";
  for (const s of sentences.segment(text)) {
    found = s.segment;
    if (s.index + s.segment.length > through * text.length) break;
  }
  return found.trim();
}

/** The heading of the chapter holding block `i`. */
export function chapterTitle(blocks: ContentBlock[], i: number) {
  const spine = blocks[i]?.spine;
  return blocks.find((b) => b.spine === spine && b.kind === "heading")?.text;
}

/** Each chapter's (spine item's) first and last block index. */
export function spineRanges(blocks: ContentBlock[]) {
  const out = new Map<number, [number, number]>();
  for (const [i, b] of blocks.entries())
    out.set(b.spine, [out.get(b.spine)?.[0] ?? i, i]);
  return out;
}

/** The block to open at: the saved one, else the first. */
export function startIndex(blocks: ContentBlock[], position: Position | null) {
  return Math.max(
    0,
    blocks.findIndex((b) => b.id === position?.blockId),
  );
}

/**
 * The audio time to save. Listening: the player's. Reading: the block's time, or with no
 * map (reprocessing dropped it) the saved time, so reading doesn't reset listening to 0.
 */
export function savedMs(
  mode: Mode,
  map: BlockMap | null,
  i: number,
  playerMs: number,
  saved: Position | null,
) {
  if (mode === "listen") return playerMs;
  return map ? timeOf(map, i) : (saved?.ms ?? 0);
}

/** About a page of text, in characters: an image counts as one. */
export const PAGE_CHARS = 1000;

/** Where each block starts, in characters into the book, plus the book's end. */
export function charStarts(blocks: ContentBlock[]) {
  const out = [0];
  for (const [i, b] of blocks.entries())
    out.push((out[i] ?? 0) + (b.kind === "image" ? PAGE_CHARS : b.text.length));
  return out;
}

/**
 * Characters per page, over the chapters laid out so far that run past one page (a short
 * chapter, like a part title, says nothing about a full page); `fallback` until there is one.
 */
export function charsPerPage(
  measured: Iterable<[chars: number, pages: number]>,
  fallback: number,
) {
  let chars = 0;
  let pages = 0;
  for (const [c, n] of measured)
    if (n > 1) {
      chars += c;
      pages += n;
    }
  return Math.max(1, pages ? chars / pages : fallback);
}

/**
 * Book-wide pages around the open chapter (blocks `first`–`last`, `pages` pages long):
 * the other chapters are counted at `per` characters a page.
 * shortcut: an estimate, so the total can shift a little as chapters are measured;
 * paginate every chapter if readers notice.
 */
export function bookPages(
  starts: number[],
  first: number,
  last: number,
  pages: number,
  per: number,
) {
  const begin = starts[first] ?? 0;
  const end = starts[last + 1] ?? begin;
  const before = Math.round(begin / per);
  const after = Math.round(((starts.at(-1) ?? end) - end) / per);
  return { before, total: before + pages + after, per, end, pages };
}

/**
 * The book page (from 0) holding block `i` outside the open chapter: `blockAtPage` reversed.
 * Kept to the book's pages, which rounding around a short chapter can leave one short.
 */
export function pageAt(
  starts: number[],
  book: ReturnType<typeof bookPages>,
  i: number,
) {
  const at = starts[i] ?? 0;
  const p =
    at < book.end
      ? Math.min(book.before - 1, Math.floor(at / book.per))
      : book.before + book.pages + Math.floor((at - book.end) / book.per);
  return Math.min(book.total - 1, Math.max(0, p));
}

/** The block at book page `p` (from 0), a page outside the open chapter. */
export function blockAtPage(
  starts: number[],
  book: ReturnType<typeof bookPages>,
  p: number,
) {
  const at =
    p < book.before
      ? p * book.per
      : book.end + (p - book.before - book.pages) * book.per;
  let i = 0;
  while (i + 2 < starts.length && (starts[i + 1] ?? 0) <= at) i++;
  return i;
}
