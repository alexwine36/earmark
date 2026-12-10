// What the book screen shows, as pure functions of the book, its map and where we are.
import type { Mode } from "@repo/bindings";
import type { BlockMap, BookDetail, ContentBlock, Position } from "./client";
import { listenStart, timedStep, timeOf } from "./sync";

/** Why Listen can't start from block `i`, or undefined when it can. */
export function unavailable(
  book: BookDetail,
  map: BlockMap | null,
  i: number,
): { label: string; reason: string } | undefined {
  if (book.audioMs.length === 0)
    return {
      label: "no audio",
      reason:
        book.status === "audiobookMissing"
          ? "This book has no audiobook yet."
          : "The server couldn't read this book's audio.",
    };
  if (!map)
    return {
      label: "not synced",
      reason:
        "Processing hasn't matched the audio to the text yet. You can listen once it has.",
    };
  if (!listenStart(map, i))
    return {
      label: "not synced here",
      reason:
        "Audio sync doesn't reach this part of the book yet. It fills in as processing goes on.",
    };
  return undefined;
}

/** How far the narrator at `ms` is into block `i`, 0–1. */
export function through(map: BlockMap | null, i: number, ms: number) {
  if (!map) return 0;
  const start = timeOf(map, i);
  const next = timeOf(map, timedStep(map, i, 1));
  return Math.min(1, Math.max(0, (ms - start) / Math.max(1, next - start)));
}

/** The heading of the chapter holding block `i`. */
export function chapterTitle(blocks: ContentBlock[], i: number) {
  const spine = blocks[i]?.spine;
  return blocks.find((b) => b.spine === spine && b.kind === "heading")?.text;
}

/** How far through the book block `i` is, in whole percent. */
export function readPercent(i: number, count: number) {
  return Math.round((100 * i) / Math.max(1, count - 1));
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
