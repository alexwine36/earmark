// The book page's chapters, sync map and position line, as pure functions of the book's text,
// map and position (docs/ux.md, "Confidence" and "Core flows").
import type { AudioChapter, Place, State } from "@repo/bindings";
import { chapterKeys, type TocEntry, toc, tocAt } from "./book-state";
import type { BlockMap, ContentBlock } from "./client";
import { minutes } from "./player";
import { chapterSpan } from "./sync";

type Chapter = TocEntry & {
  /**
   * Synced if most of its blocks are (anchored if most of those are), the weaker on a tie;
   * none without a map.
   */
  state?: State;
};

/** Each chapter (`toc`) in reading order, with its sync state. */
export function chapters(blocks: ContentBlock[], map: BlockMap | null) {
  return toc(blocks).map((c): Chapter => {
    if (!map) return c;
    const count = { anchored: 0, guessed: 0, unresolved: 0 };
    const [first, last] = c.whole ?? [c.first, c.last];
    for (const b of map.blocks.slice(first, last + 1)) count[b.state]++;
    const { anchored: a, guessed: g, unresolved: u } = count;
    // Synced or not first, so 35 anchored and 30 guessed outweigh 35 unresolved.
    const state: State =
      a + g > u ? (a > g ? "anchored" : "guessed") : "unresolved";
    return { ...c, state };
  });
}

/**
 * The book page's sync bar and line, which agree: the narrated chapters (not `unnarrated`),
 * each weighing its block count (a chapter the book's contents splits counts once, whole), and the share of them synced, closely or surely, with the
 * audio time it stands for; and when notes are left out, a note saying so. Nothing narrated
 * synced (no map, no match) isn't synced yet.
 */
export function syncOf(list: Chapter[], totalMs: number) {
  const bar = list
    .filter((c) => !c.unnarrated && (c.whole?.[0] ?? c.first) === c.first)
    .map((c) => {
      const [first, last] = c.whole ?? [c.first, c.last];
      return { state: c.state, size: last - first + 1 };
    });
  const sum = (s: typeof bar) => s.reduce((n, c) => n + c.size, 0);
  const done = sum(
    bar.filter((c) => c.state === "anchored" || c.state === "guessed"),
  );
  const all = sum(bar);
  if (!done) return { bar, line: "Not synced yet" };
  // Never "about 100%" short of it, nor "about 0%" past nothing.
  const pct = Math.min(99, Math.max(1, Math.round((100 * done) / all)));
  const total = minutes(totalMs);
  const synced = minutes((totalMs * done) / all);
  const line =
    done === all
      ? `Fully synced${totalMs ? ` (${total})` : ""}`
      : // No "(8 min of 8 min)" when the synced time rounds to the whole.
        `About ${pct}% synced${totalMs && synced !== total ? ` (${synced} of ${total})` : ""}`;
  const note = list.some((c) => c.notes)
    ? "Notes and sources aren't narrated, so they aren't counted."
    : undefined;
  return { bar, line, note };
}

/**
 * Share of the synced blocks the narrator skips (`MappedBlock.skipped`) above which the
 * audiobook is abridged. Measured with the dense pass run to full coverage (#125):
 * abridged Leonardo da Vinci skips 45%; unabridged Unruly 7%, Franklin 2% (Mythos 3%, #119).
 * Of all blocks it would be 19% against 4%: unsynced text says nothing about the narrator.
 */
const ABRIDGED_SKIPPED = 0.15;

/** Whether the audiobook is abridged: the map has it skip enough of the synced text. */
export function abridged(map: BlockMap | null) {
  const synced = map?.blocks.filter((b) => b.startMs != null) ?? [];
  const skipped = synced.filter((b) => b.skipped).length;
  return skipped > ABRIDGED_SKIPPED * synced.length;
}

/** The audio chapter playing at `ms`: its index, -1 before the first. */
export const audioChapterAt = (list: AudioChapter[], ms: number) =>
  list.filter((c) => c.startMs <= ms).length - 1;

/** [start, end) in ms of audio chapter `k`; the whole book without chapters. */
export const audioChapterSpan = (
  list: AudioChapter[],
  k: number,
  totalMs: number,
): [number, number] => [list[k]?.startMs ?? 0, list[k + 1]?.startMs ?? totalMs];

/**
 * Where block `i`, at audio time `ms`, is: its chapter and the audio left in it. Without
 * text, the audiobook's own chapters (or the whole book) stand in.
 */
export function placeOf(
  blocks: ContentBlock[],
  map: BlockMap | null,
  audioChapters: AudioChapter[],
  i: number,
  ms: number,
  totalMs: number,
): Place {
  if (!blocks.length) {
    const k = audioChapterAt(audioChapters, ms);
    const end = audioChapterSpan(audioChapters, k, totalMs)[1];
    return {
      chapter: audioChapters[k]?.title ?? null,
      chapterLeftMs: totalMs ? Math.max(0, end - ms) : null,
    };
  }
  const list = toc(blocks);
  const chapter = tocAt(list, i)?.title ?? null;
  // Outside a chapter (front matter), no time left: the line falls back to the percentage.
  const end =
    chapter && map
      ? chapterSpan(chapterKeys(blocks, list), map, i, totalMs)[1]
      : null;
  return { chapter, chapterLeftMs: end == null ? null : Math.max(0, end - ms) };
}

/** A place in words: "I. The River Bank · about 12 min left in the chapter". */
export function placeWords({ chapter, chapterLeftMs }: Place) {
  // "about 12 min", but plain "less than a minute" (minutes() rounds to whole minutes).
  const about = (ms: number) =>
    ms < 30_000 ? minutes(0) : `about ${minutes(ms)}`;
  const left =
    chapterLeftMs != null &&
    `${about(chapterLeftMs)} left${chapter ? " in the chapter" : ""}`;
  return [chapter, left].filter(Boolean).join(" · ") || "Started";
}
