// The book page's chapters, sync map and position line, and why Listen can't start, as pure
// functions of the book's text, map and position (docs/ux.md, "Confidence" and "Core flows").
import type { State } from "@repo/bindings";
import { chapterTitle, spineRanges, startIndex } from "./book-state";
import type { BlockMap, BookDetail, ContentBlock, Position } from "./client";
import { minutes } from "./player";
import { chapterSpan, listenStart, timedStep } from "./sync";

type Chapter = {
  spine: number;
  title: string;
  /** Its blocks' most common sync state, the weaker on a tie; none without a map. */
  state?: State;
};

/** Each chapter (spine item) in reading order. */
export function chapters(blocks: ContentBlock[], map: BlockMap | null) {
  return [...spineRanges(blocks)].map(([spine, [lo, hi]], n): Chapter => {
    let state: State | undefined;
    if (map) {
      const count = { anchored: 0, guessed: 0, unresolved: 0 };
      for (const b of map.blocks.slice(lo, hi + 1)) count[b.state]++;
      // A tie goes to the weaker state (keys run strongest first), and no blocks to unresolved.
      state = (Object.keys(count) as State[]).reduce((a, b) =>
        count[b] >= count[a] ? b : a,
      );
    }
    return {
      spine,
      title: chapterTitle(blocks, lo) ?? `Chapter ${n + 1}`,
      state,
    };
  });
}

/** How many chapters from the start are synced, closely or surely, without a gap. */
export function syncedThrough(list: Chapter[]) {
  const gap = list.findIndex(
    (c) => c.state !== "anchored" && c.state !== "guessed",
  );
  return gap === -1 ? list.length : gap;
}

/** Where the reader is, in words: "I. The River Bank · about 12 min left in the chapter". */
export function positionWords(
  blocks: ContentBlock[],
  map: BlockMap | null,
  position: Position | null,
  totalMs: number,
) {
  if (!position) return "Not started";
  const i = startIndex(blocks, position);
  const title = chapterTitle(blocks, i);
  // "about 12 min", but plain "less than a minute" (minutes() rounds to whole minutes).
  const about = (ms: number) =>
    ms < 30_000 ? minutes(0) : `about ${minutes(ms)}`;
  // An audiobook alone has no chapters to name.
  if (!blocks.length) return `${about(totalMs - position.ms)} left`;
  if (!map) return title ?? "Started";
  const spines = blocks.map((b) => b.spine);
  const end = chapterSpan(spines, map, i, totalMs)[1];
  const left = `${about(end - position.ms)} left in the chapter`;
  return title ? `${title} · ${left}` : left;
}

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
  const title =
    next > i &&
    chapters(blocks, null).find((c) => c.spine === blocks[next]?.spine)?.title;
  return {
    label: "not synced here",
    reason: title
      ? `Audio sync starts at ${title}.`
      : "Audio sync doesn't reach this part of the book yet.",
  };
}
