// The book page's chapters, sync map and position line, as pure functions of the book's text,
// map and position (docs/ux.md, "Confidence" and "Core flows").
import type { AudioChapter, Place, State } from "@repo/bindings";
import {
  chapterKeys,
  NOTES,
  type TocEntry,
  toc,
  tocAt,
  unnarrated,
} from "./book-state";
import type { BlockMap, ContentBlock } from "./client";
import { minutes } from "./player";
import { chapterSpan } from "./sync";

type Chapter = TocEntry & {
  /** Its blocks' most common sync state, the weaker on a tie; none without a map. */
  state?: State;
};

/** Each chapter (`toc`) in reading order, with its sync state. */
export function chapters(blocks: ContentBlock[], map: BlockMap | null) {
  return toc(blocks).map((c): Chapter => {
    if (!map) return c;
    const count = { anchored: 0, guessed: 0, unresolved: 0 };
    for (const b of map.blocks.slice(c.first, c.last + 1)) count[b.state]++;
    // A tie goes to the weaker state (keys run strongest first), and no blocks to unresolved.
    const state = (Object.keys(count) as State[]).reduce((a, b) =>
      count[b] >= count[a] ? b : a,
    );
    return { ...c, state };
  });
}

/**
 * The book page's sync line: of the narrated chapters (not `unnarrated`), how many from the
 * start are synced, closely or surely, without a gap; and when notes are left out of that
 * count, a note saying so. Nothing narrated synced (no map, no match) isn't synced yet.
 */
export function syncWords(list: Chapter[]): { line: string; note?: string } {
  const narrated = list.filter((c) => !unnarrated(c));
  const synced = (c: Chapter) =>
    c.state === "anchored" || c.state === "guessed";
  if (!narrated.some(synced)) return { line: "Not synced yet" };
  const gap = narrated.findIndex((c) => !synced(c));
  return {
    line: `Synced through chapter ${gap === -1 ? narrated.length : gap} of ${narrated.length}`,
    note: list.some((c) => NOTES.test(c.title))
      ? "Notes and sources aren't narrated, so they aren't counted."
      : undefined,
  };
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
