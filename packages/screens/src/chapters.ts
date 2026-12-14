// The book page's chapters, sync map and position line, as pure functions of the book's text,
// map and position (docs/ux.md, "Confidence" and "Core flows").
import type { AudioChapter, Place, State } from "@repo/bindings";
import { chapterKeys, type TocEntry, toc, tocAt } from "./book-state";
import type { BlockMap, ContentBlock } from "./client";
import { minutes } from "./player";
import { chapterSpan } from "./sync";

type Chapter = TocEntry & {
  /** Its blocks' most common sync state, the weaker on a tie; none without a map. */
  state?: State;
  /** Some of it is in the audio; unset without a map. Notes and sources never are. */
  narrated?: boolean;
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
    return { ...c, state, narrated: count.anchored + count.guessed > 0 };
  });
}

/**
 * Of the narrated chapters, how many from the start are synced, closely or surely, without
 * a gap, and how many there are: what the sync is measured against. The narration runs
 * from the first chapter with any of it to the last, so one that failed between is a gap.
 */
export function syncedThrough(list: Chapter[]) {
  const at = list.flatMap((c, k) => (c.narrated ? [k] : []));
  const narrated = list.slice(at[0] ?? 0, (at.at(-1) ?? -1) + 1);
  const gap = narrated.findIndex((c) => c.state === "unresolved");
  return { through: gap === -1 ? narrated.length : gap, of: narrated.length };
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
