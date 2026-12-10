// The switch logic of docs/ux.md ("The switch moment"), as pure functions over the block
// map. Block indexes are shared by the book's content and its map (same order, same ids).
import type { BlockMap, State } from "@repo/bindings";

/** Playback starts this long before a block, so its first word isn't cut off. */
export const LEAD_MS = 1500;
/** A guessed start may run this early: replaying beats missing words (decision 2). */
const MAX_EARLY_MS = 20_000;

/** Global time → audio file and offset in it. `audioMs` is each file's duration. */
export function locate(audioMs: number[], ms: number) {
  let start = 0;
  for (const [file, d] of audioMs.entries()) {
    if (ms < start + d || file === audioMs.length - 1)
      return { file, offset: Math.min(Math.max(0, ms - start), d) };
    start += d;
  }
  return { file: 0, offset: 0 };
}

/** File and offset → global time. */
export function globalMs(audioMs: number[], file: number, offset: number) {
  return audioMs.slice(0, file).reduce((a, b) => a + b, 0) + offset;
}

const startOf = (map: BlockMap, i: number) => map.blocks[i]?.startMs ?? null;

/**
 * The block playing at `ms`: the last block with a time at or before it, looking ahead by
 * the lead-in so a switch shows the block it started for. -1 before the first block.
 */
export function blockAt(map: BlockMap, ms: number): number {
  let found = -1;
  for (const [i, b] of map.blocks.entries()) {
    if (b.startMs == null) continue;
    if (b.startMs > ms + LEAD_MS) break;
    found = i;
  }
  return found;
}

/** The last anchor (time, block) at or before block `i`. */
function anchorBefore(map: BlockMap, i: number) {
  let found: [number, number] | undefined;
  for (const a of map.anchors) if (a[1] <= i) found = a;
  return found;
}

function lastAnchoredBefore(map: BlockMap, i: number) {
  for (let j = i; j >= 0; j--)
    if (map.blocks[j]?.state === "anchored") return j;
  return -1;
}

/** Where a switch lands: `index` is the block it lands on, `kind` how sure that is. */
type Landing = { kind: State; index: number };

/**
 * Read → Listen from block `i`: where playback starts, or null when nothing before it is
 * synced. Anchored: its start minus the lead-in. Guessed: early, at the previous anchor but
 * at most 20 s early. Unresolved: the nearest anchored block before it.
 */
export function listenStart(
  map: BlockMap,
  i: number,
): (Landing & { ms: number }) | null {
  const b = map.blocks[i];
  const start = startOf(map, i);
  if (b?.state === "anchored" && start != null)
    return { kind: "anchored", index: i, ms: Math.max(0, start - LEAD_MS) };
  if (b?.state === "guessed" && start != null) {
    const anchor = anchorBefore(map, i)?.[0] ?? 0;
    const early = Math.max(anchor, start - MAX_EARLY_MS);
    return {
      kind: "guessed",
      index: i,
      ms: Math.max(0, Math.min(early, start - LEAD_MS)),
    };
  }
  const j = lastAnchoredBefore(map, i);
  const sure = startOf(map, j);
  if (j < 0 || sure == null) return null;
  return { kind: "unresolved", index: j, ms: Math.max(0, sure - LEAD_MS) };
}

/**
 * Listen → Read at `ms`: the block to land on and the blocks to wash. Guessed washes the
 * error range (between its anchors, at most two blocks each side). When the narrator may
 * be in an unsynced stretch, it lands at the last sure block instead.
 */
export function readLanding(
  map: BlockMap,
  ms: number,
): (Landing & { lo: number; hi: number }) | null {
  const i = blockAt(map, ms);
  if (i < 0) return null;
  if (map.blocks[i + 1]?.state === "unresolved") {
    const j = lastAnchoredBefore(map, i);
    if (j >= 0) return { kind: "unresolved", index: j, lo: j, hi: j };
  }
  if (map.blocks[i]?.state !== "guessed")
    return { kind: "anchored", index: i, lo: i, hi: i };
  const prev = anchorBefore(map, i)?.[1] ?? -1;
  const next = map.anchors.find(([, b]) => b > i)?.[1] ?? map.blocks.length;
  return {
    kind: "guessed",
    index: i,
    lo: Math.max(prev + 1, i - 2),
    hi: Math.min(next - 1, i + 2),
  };
}

/** The audio time a block stands for: its start, else the last start before it, else 0. */
export function timeOf(map: BlockMap | null, i: number) {
  if (!map) return 0;
  for (let j = i; j >= 0; j--) {
    const t = startOf(map, j);
    if (t != null) return t;
  }
  return 0;
}

/** The next (or previous, `step` -1) block with a time, from block `i`. */
export function timedStep(map: BlockMap, i: number, step: 1 | -1) {
  for (let j = i + step; j >= 0 && j < map.blocks.length; j += step)
    if (startOf(map, j) != null) return j;
  return i;
}

/** [start, end) in ms of the chapter (spine item) holding block `i`. */
export function chapterSpan(
  spines: number[],
  map: BlockMap,
  i: number,
  totalMs: number,
): [number, number] {
  const spine = spines[i];
  let start: number | undefined;
  for (const [j, s] of spines.entries()) {
    const t = startOf(map, j);
    if (t == null) continue;
    if (s === spine) start ??= t;
    if (spine !== undefined && s > spine) return [start ?? 0, t];
  }
  return [start ?? 0, totalMs];
}

/** A block's box on screen, in DOM order. */
export type BlockBox = { index: number; top: number; left: number };

/**
 * "Here" when reading: the block at the reading line (`line`, about 30% down), among the
 * boxes on the visible page (`left` ≤ x < `right`). A paragraph split across pages has a box
 * per page. Falls back to the first visible block.
 */
export function blockAtLine(
  boxes: BlockBox[],
  line: number,
  left: number,
  right: number,
) {
  let first: number | undefined;
  let atLine: number | undefined;
  for (const b of boxes) {
    if (b.left < left || b.left >= right) continue;
    first ??= b.index;
    if (b.top <= line) atLine = b.index;
  }
  return atLine ?? first;
}
