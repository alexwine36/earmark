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
 * The book page's sync bar and line, which agree: the narrated chapters (not `unnarrated`),
 * each weighing its block count, and the share of them synced, closely or surely, with the
 * audio time it stands for; and when notes are left out, a note saying so. Nothing narrated
 * synced (no map, no match) isn't synced yet.
 */
export function syncOf(list: Chapter[], totalMs: number) {
  const bar = list
    .filter((c) => !unnarrated(c))
    .map((c) => ({ state: c.state, size: c.last - c.first + 1 }));
  const sum = (s: typeof bar) => s.reduce((n, c) => n + c.size, 0);
  const done = sum(
    bar.filter((c) => c.state === "anchored" || c.state === "guessed"),
  );
  const all = sum(bar);
  if (!done) return { bar, line: "Not synced yet" };
  // Never "about 100%" short of it, nor "about 0%" past nothing.
  const pct = Math.min(99, Math.max(1, Math.round((100 * done) / all)));
  const time = (of: string) => (totalMs ? ` (${of})` : "");
  const line =
    done === all
      ? `Fully synced${time(minutes(totalMs))}`
      : `About ${pct}% synced${time(`${minutes((totalMs * done) / all)} of ${minutes(totalMs)}`)}`;
  const note = list.some((c) => NOTES.test(c.title))
    ? "Notes and sources aren't narrated, so they aren't counted."
    : undefined;
  return { bar, line, note };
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
