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

const segmenter = new Intl.Segmenter(undefined, { granularity: "sentence" });

/** `text` cut into sentences, their spaces kept, so they join back into `text`. */
export const sentences = (text: string) =>
  Array.from(segmenter.segment(text), (s) => s.segment);

/** Which of a paragraph's `sentences` is `through` (0–1) of the way in, at an even pace: the narrator's; -1 with none. */
export function sentenceAt(sentences: string[], through: number) {
  let left = through * sentences.reduce((n, s) => n + s.length, 0);
  for (const [i, s] of sentences.entries()) {
    left -= s.length;
    if (left < 0) return i;
  }
  return sentences.length - 1;
}

/**
 * Which of block `i`'s `sentences` the narrator reads at `ms`; -1 for a skipped block, where
 * that isn't known: an abridged reading leaves out sentences an even pace would point at.
 */
export const sentenceNow = (
  map: BlockMap | null,
  i: number,
  sentences: string[],
  ms: number,
) =>
  map?.blocks[i]?.skipped ? -1 : sentenceAt(sentences, through(map, i, ms));

/** A front-matter heading, the whole of it: "Contents", "Title Page", not "Cover Story". */
const FRONT =
  /^(cover|half[- ]title( page)?|title( page)?|copyright( page)?|(table of )?contents|dedication|epigraph|praise( for .+)?|maps?|cast of characters|dramatis personae)\.?$/i;
/** Matter anywhere, the back included, that isn't the book's: copyright, the author's note. */
const BACK = /^(copyright( page)?|also by .+|about the authors?)\.?$/i;
const matter = (title: string) => FRONT.test(title) || BACK.test(title);
/** The endnotes' heading. */
const NOTES =
  /^(((end|reference|source) ?)?notes( (and|on) sources)?|a note on (the )?sources)\.?$/i;
/** A section's bare name, as the notes name theirs: "Chapter 12", "Part II". */
const SECTION = /^(chapter|part)\s+\S+\.?$/i;
/** Matter that isn't narrated: back matter, which also ends the notes, and the cast. */
const UNNARRATED =
  /^(index|bibliography|(selected )?sources|acknowledge?ments|glossary|(illustration|photo(graph)?|picture|image) credits|((main|principal) )?characters|list of characters)\b/i;

/**
 * The narrated book's last block: the end of the last chapter that isn't notes or back
 * matter (`TocEntry.unnarrated`), else the last block; -1 without text.
 */
export const narratedEnd = (blocks: ContentBlock[], list = toc(blocks)) =>
  list.filter((c) => !c.unnarrated).at(-1)?.last ?? blocks.length - 1;

/** The audio's last 30 s, where the closing credits are, count as its end. */
const END_MS = 30_000;

/**
 * Whether a save at block `i` and audio `ms` is at the book's end: at its last narrated
 * block (`end`, from `narratedEnd`), not in the notes or back matter after it; or while
 * listening, in the audio's closing seconds (at most its second half, for a short one).
 */
export const atEnd = (
  end: number,
  i: number,
  mode: Mode,
  ms: number,
  totalMs: number,
) =>
  (end >= 0 && i === end) ||
  (mode === "listen" &&
    totalMs > 0 &&
    ms >= totalMs - Math.min(END_MS, totalMs / 2));

type Place = { blockId: string; ms: number };

/**
 * The reader's finished state between saves. `from`: for a book finished when it was opened,
 * the place it opened at, until the reader moves off it; nothing is saved till then.
 */
export type Finishing = { finished: boolean; from?: Place };

/**
 * The state after a save at `p` (docs/ux.md, Finished): reaching the end finishes the book.
 * A book finished when it was opened stays finished until a save moves off where it
 * opened; then it's being read again.
 */
export function afterSave(s: Finishing, p: Place, end: boolean): Finishing {
  if (s.from)
    return p.blockId === s.from.blockId && p.ms === s.from.ms
      ? s
      : { finished: end };
  return end ? { finished: true } : s;
}

/**
 * A chapter of the book: its name, its first and last block index, if it's inside another
 * entry (shown indented), and if it isn't narrated (by its name, or as a section of the notes),
 * which leaves it out of the synced share.
 */
export type TocEntry = {
  title: string;
  first: number;
  last: number;
  nested?: true;
  unnarrated?: true;
  /** It's the notes, by its heading: the sync line says they aren't counted. */
  notes?: true;
  /**
   * The chapter it's a part of, by its headings, when the book's own contents splits that:
   * its sync state and its share of the sync are the whole chapter's.
   */
  whole?: [number, number];
};

/** A table of contents' name for where to start reading, not a chapter's. */
const START = /^(begin reading|start( reading| here)?)$/i;

/**
 * The book's chapters, named one way for the book page and the reader's Contents. Their
 * headings decide where chapters run and which are narrated (`headingToc`). The book's own
 * table of contents (`ContentBlock.nav`), where it has one, only names and nests them: an
 * entry on a chapter's opening (up to its first paragraph) names it, and one further in starts
 * a part of it there, to name and open. An entry outside every chapter (front or back matter)
 * is left out, and one is nested only inside another that's listed.
 */
export function toc(blocks: ContentBlock[]) {
  const out: TocEntry[] = [];
  // The entries the next one may be inside: their depths, and whether they're listed.
  const open: { depth: number; listed: boolean }[] = [];
  /** Puts an entry at `depth` in `open`: whether it's inside a listed one. */
  const place = (depth: number, listed: boolean) => {
    while ((open.at(-1)?.depth ?? -1) >= depth) open.pop();
    const inside = !!open.at(-1)?.listed;
    open.push({ depth, listed });
    return inside;
  };
  let from = 0;
  for (const c of headingToc(blocks)) {
    for (let i = from; i < c.first; i++) {
      const nav = blocks[i]?.nav;
      if (nav) place(nav.depth, false);
    }
    from = c.last + 1;
    const head: TocEntry = { ...c };
    let at = head;
    out.push(at);
    const k = blocks
      .slice(c.first, c.last + 1)
      .findIndex((b) => b.kind === "paragraph");
    const opening = k < 0 ? c.last : c.first + k;
    let named = false;
    for (let i = c.first; i <= c.last; i++) {
      const nav = blocks[i]?.nav;
      if (!nav || START.test(nav.title)) continue;
      const nested = (place(nav.depth, true) || c.nested) && {
        nested: true as const,
      };
      if (!named && i <= opening) {
        named = true;
        at.title = nav.title;
        Object.assign(at, nested);
        continue;
      }
      at.last = i - 1;
      head.whole = [c.first, c.last];
      at = {
        title: nav.title,
        first: i,
        last: c.last,
        whole: head.whole,
        ...nested,
        ...(c.unnarrated && { unnarrated: true as const }),
      };
      out.push(at);
    }
  }
  return out;
}

/**
 * The book's chapters by their headings. Front matter (by its heading, or a contents page of links) runs to its last item before the
 * first chapter's. After it, a spine item with a
 * heading is a chapter (unless it's copyright or the author's note). When most
 * items have a heading, an untitled item continues the chapter before it; else headings
 * are only a few (a Prologue, the Acknowledgements) and untitled items are numbered,
 * leaving out image-only ones. The sections after a Notes heading at the back are nested
 * in it, up to the next back matter (Index, Acknowledgements).
 */
function headingToc(blocks: ContentBlock[]) {
  const index = new Map(blocks.map((b, i) => [b.id, i]));
  const spine = [...spineRanges(blocks).values()].map(([first, last]) => {
    const own = blocks.slice(first, last + 1);
    const heading = own.find((b) => b.kind === "heading");
    const paragraphs = own.filter((b) => b.kind === "paragraph");
    const links = paragraphs.flatMap((b) => (b.link ? [b.link] : []));
    return {
      first,
      last,
      title: heading?.text.replace(/\s+/g, " ").trim(),
      images: own.every((b) => b.kind === "image"),
      // A links page (most of its paragraphs link into the book): the furthest block it opens.
      reach:
        links.length * 2 > paragraphs.length
          ? Math.max(...links.map((l) => index.get(l) ?? -1))
          : undefined,
    };
  });
  const lastQuarter =
    spine[Math.floor(spine.length * 0.75)]?.first ?? Number.POSITIVE_INFINITY;
  // Front matter by its heading, or a links page that's the book's contents under any name
  // ("Questions"): it reaches past the next titled links page or into the last quarter of
  // the book. A part's opener ("Volume I", "The Shire") lists only its own chapters.
  const items = spine.map((it, i) => {
    const nextOpener = spine
      .slice(i + 1)
      .find((n) => n.title && n.reach !== undefined)?.first;
    return {
      ...it,
      front:
        (!!it.title && matter(it.title)) ||
        (it.reach !== undefined &&
          (it.reach >= lastQuarter ||
            it.reach > (nextOpener ?? Number.POSITIVE_INFINITY))),
    };
  });
  const firstChapter = items.findIndex((it) => it.title && !it.front);
  // Front matter: up to its last heading before the first chapter's. With no chapter
  // headings, only one in the first half counts, so a Copyright at the back cuts nothing.
  let cut = -1;
  for (const [i, it] of items.entries())
    if (
      it.front &&
      (firstChapter < 0 ? i * 2 <= items.length : i < firstChapter)
    )
      cut = i;
  const body = items.slice(cut + 1);
  const text = body.filter(
    (it) => !it.images && !(it.title && BACK.test(it.title)),
  );
  const titled = text.filter((it) => it.title).length;
  const headed = titled > 0 && titled * 2 >= text.length;
  const out: TocEntry[] = [];
  const numbered = new Set<TocEntry>();
  let n = 0;
  for (const { first, last, title, images } of body) {
    const prev = out.at(-1);
    if (title) {
      if (!BACK.test(title)) out.push({ title, first, last });
    } else if (headed) {
      if (prev?.last === first - 1) prev.last = last;
    } else if (!images) {
      out.push({ title: `Chapter ${++n}`, first, last });
      numbered.add(out[out.length - 1] as TocEntry);
    }
  }
  // The notes are back matter: only a Notes heading after the book's last chapter of its
  // own (not a bare "Chapter 12" or back matter) nests what follows, up to back matter.
  let notes = -1;
  for (const [k, c] of out.entries())
    if (NOTES.test(c.title)) notes = notes < 0 ? k : notes;
    else if (
      numbered.has(c) ||
      (!SECTION.test(c.title) && !UNNARRATED.test(c.title))
    )
      notes = -1;
  for (const c of notes < 0 ? [] : out.slice(notes + 1)) {
    if (UNNARRATED.test(c.title)) break;
    c.nested = true;
    c.unnarrated = true;
  }
  for (const c of out) {
    if (NOTES.test(c.title)) c.notes = true;
    if (c.notes || UNNARRATED.test(c.title)) c.unnarrated = true;
  }
  return out;
}

/** The chapter holding block `i`, if it's in one. */
export const tocAt = (list: TocEntry[], i: number) =>
  list.find((c) => c.first <= i && i <= c.last);

/** The name of the chapter holding block `i`. */
export const chapterTitle = (blocks: ContentBlock[], i: number) =>
  tocAt(toc(blocks), i)?.title;

/**
 * Per block, the first block of its chapter (`toc`), or of its spine item outside one: the
 * groups `chapterSpan` times, so a chapter's time left matches its name.
 */
export function chapterKeys(blocks: ContentBlock[], list = toc(blocks)) {
  const ranges = spineRanges(blocks);
  let k = 0;
  return blocks.map((b, i) => {
    // Chapters run in order: walk them alongside the blocks.
    while ((list[k]?.last ?? Infinity) < i) k++;
    const c = list[k];
    return c && c.first <= i ? c.first : (ranges.get(b.spine)?.[0] ?? i);
  });
}

/** Each chapter's (spine item's) first and last block index. */
export function spineRanges(blocks: ContentBlock[]) {
  const out = new Map<number, [number, number]>();
  for (const [i, b] of blocks.entries())
    out.set(b.spine, [out.get(b.spine)?.[0] ?? i, i]);
  return out;
}

/** The block to open at: the first of `ids` the book has (a chapter's, the saved one), else 0. */
export function startIndex(
  blocks: ContentBlock[],
  ...ids: (string | undefined)[]
) {
  for (const id of ids) {
    const i = blocks.findIndex((b) => b.id === id);
    if (i >= 0) return i;
  }
  return 0;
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

/** A caption's label: "Fig. 21." → fig, 21; "Plate IV" → plate, IV. */
const LABEL = /^(fig\.|figure|plate)\s+([\divxlc]+\b)?/i;

/** A caption: a `figcaption`, or a paragraph that starts "Fig.", "Figure" or "Plate". */
const isCaption = (b: ContentBlock | undefined) =>
  b?.kind === "paragraph" &&
  (b.id.includes("/figcaption") || LABEL.test(b.text));

/** Alt text that names nothing: "Image", "img3", none. */
const NAMELESS = /^(image|img|picture|figure|illustration|photo)?[\s\d._-]*$/i;

/** The caption of picture `k`: the block after it (and the pictures right after it). */
function captionOf(blocks: ContentBlock[], k: number) {
  let j = k + 1;
  while (blocks[j]?.kind === "image") j++;
  return isCaption(blocks[j]) ? blocks[j] : undefined;
}

/** What picture `k` is called: its caption, else its alt text if that says anything. */
export function pictureName(blocks: ContentBlock[], k: number) {
  const caption = captionOf(blocks, k);
  if (caption) return caption.text;
  const alt = blocks[k]?.text ?? "";
  return NAMELESS.test(alt) ? undefined : alt;
}

/**
 * The pictures in chapter `key` (`keys`: each block's chapter), as block indexes; not an
 * `<img>` without a `src`, which the reader skips too.
 */
export const chapterPictures = (
  blocks: ContentBlock[],
  keys: number[],
  key: number | undefined,
) =>
  [...blocks.keys()].filter((k) => {
    const b = blocks[k];
    return keys[k] === key && b?.kind === "image" && b.href !== "";
  });

/**
 * Where the narrator at block `i` is among the chapter's pictures `list` (docs/ux.md,
 * "Pictures while listening"). A picture shows from the paragraph that mentions its caption's
 * label ("see fig. 21"), the nearest one before it in its chapter, else from the text just
 * before it; through the second text paragraph after it. Captions don't count, nor paragraphs
 * the narrator skips (`map`): a picture in a skipped stretch shows once the narration is past
 * it. `last`: the one showing, else the last one reached (-1: none); `on`: one is showing.
 */
export function pictureAt(
  blocks: ContentBlock[],
  keys: number[],
  list: number[],
  i: number,
  map: BlockMap | null,
) {
  const inChapter = (j: number, k: number) => j >= 0 && keys[j] === keys[k];
  const from = (k: number) => {
    let j = k;
    while (blocks[j - 1]?.kind === "image" && inChapter(j - 1, k)) j--;
    const [, word, n] = captionOf(blocks, k)?.text.match(LABEL) ?? [];
    if (word && n) {
      const said = new RegExp(
        `\\b${/plate/i.test(word) ? "plate" : "fig(\\.|ure)?"}\\s*${n}\\b`,
        "i",
      );
      for (let m = j - 1; inChapter(m, k); m--)
        if (said.test(blocks[m]?.text ?? "")) return m;
    }
    return inChapter(j - 1, k) ? j - 1 : j;
  };
  const past = (k: number) => {
    let n = 0;
    for (let j = k + 1; j <= i && n < 3; j++) {
      const b = blocks[j];
      if (b?.kind !== "image" && !isCaption(b) && !map?.blocks[j]?.skipped) n++;
    }
    return n;
  };
  // Where windows overlap, the one that started latest: the narration is heading for it.
  let last = -1;
  let start = -1;
  list.forEach((k, n) => {
    const s = from(k);
    if (s > start && s <= i && past(k) <= 2) [last, start] = [n, s];
  });
  return last >= 0
    ? { last, on: true }
    : { last: list.filter((k) => k <= i).length - 1, on: false };
}
