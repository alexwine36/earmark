// The switch logic of docs/ux.md ("The switch moment") over the block map. The server
// decides what is sure (states, each guessed block's bound); this file holds UX policy only:
// the lead-in, how early a guess may start, what to wash. Block indexes are shared by the
// book's content and its map (same order, same ids).
import type { BlockMap, State } from "@repo/bindings";

/** Playback starts this long before a block, so its first word isn't cut off. */
export const LEAD_MS = 1500;
/**
 * Resuming after a pause goes back a little, more the longer the pause: [pause, back] in ms,
 * longest first. Under 10 s, not at all.
 */
const RESUME_BACK = [
  [3_600_000, 15_000],
  [60_000, 5_000],
  [10_000, 2_000],
] as const;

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

/**
 * The blocks that have a time, in book order, their times not decreasing: any block timed
 * earlier than one before it is left out, such as a note printed after the text that's read
 * when it is (its reference's time).
 */
type Timed = { index: number[]; ms: number[] };
const timedCache = new WeakMap<BlockMap, Timed>();
function timed(map: BlockMap): Timed {
  let t = timedCache.get(map);
  if (!t) {
    t = { index: [], ms: [] };
    for (const [i, b] of map.blocks.entries())
      if (b.startMs != null && b.startMs >= (t.ms.at(-1) ?? 0)) {
        t.index.push(i);
        t.ms.push(b.startMs);
      }
    timedCache.set(map, t);
  }
  return t;
}

/** How many of the sorted `xs` are ≤ `v`. */
function countUpTo(xs: number[], v: number) {
  let lo = 0;
  let hi = xs.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if ((xs[mid] as number) <= v) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/**
 * The block playing at `ms`: the last block with a time at or before it, looking ahead by
 * the lead-in so a switch shows the block it started for. -1 before the first block.
 */
export function blockAt(map: BlockMap, ms: number): number {
  const t = timed(map);
  return t.index[countUpTo(t.ms, ms + LEAD_MS) - 1] ?? -1;
}

/** The audio time a block stands for: its start, else the last start before it, else 0. */
export function timeOf(map: BlockMap | null, i: number) {
  if (!map) return 0;
  const t = timed(map);
  return t.ms[countUpTo(t.index, i) - 1] ?? 0;
}

/** The next (or previous, `step` -1) block with a time, from block `i`. */
export function timedStep(map: BlockMap, i: number, step: 1 | -1) {
  const t = timed(map);
  const k = countUpTo(t.index, step > 0 ? i : i - 1);
  return t.index[step > 0 ? k : k - 1] ?? i;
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
 * synced. Anchored: its start minus the lead-in. Guessed: early, from the trusted anchor
 * before it but at most 20 s early. Unresolved: the nearest anchored block before it.
 */
export function listenStart(
  map: BlockMap,
  i: number,
): (Landing & { ms: number }) | null {
  const b = map.blocks[i];
  const start = b?.startMs;
  if (b?.state === "anchored" && start != null)
    return { kind: "anchored", index: i, ms: Math.max(0, start - LEAD_MS) };
  if (b?.state === "guessed" && start != null) {
    const early = Math.max(b.earlyMs ?? 0, start - MAX_EARLY_MS);
    return {
      kind: "guessed",
      index: i,
      ms: Math.max(0, Math.min(early, start - LEAD_MS)),
    };
  }
  const j = lastAnchoredBefore(map, i);
  const sure = map.blocks[j]?.startMs;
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
  const b = map.blocks[i];
  if (b?.state !== "guessed")
    return { kind: "anchored", index: i, lo: i, hi: i };
  const [prev, next] = b.between ?? [i - 1, i + 1];
  return {
    kind: "guessed",
    index: i,
    lo: Math.max(prev + 1, i - 2),
    hi: Math.min(next - 1, i + 2),
  };
}

/** [start, end) in ms of the chapter holding block `i`; `keys`: each block's chapter, rising. */
export function chapterSpan(
  keys: number[],
  map: BlockMap,
  i: number,
  totalMs: number,
): [number, number] {
  const key = keys[i];
  const { index, ms } = timed(map);
  let start: number | undefined;
  for (const [k, j] of index.entries()) {
    const s = keys[j];
    const t = ms[k] as number;
    if (s === undefined) continue;
    if (s === key) start ??= t;
    if (key !== undefined && s > key) return [start ?? 0, t];
  }
  return [start ?? 0, totalMs];
}

/**
 * Where playback resumes after pausing at `ms` for `pausedMs` (`RESUME_BACK`), never before
 * the start of the block playing (with its lead-in). Without a map, the book has no blocks.
 */
export function resumeAt(map: BlockMap | null, ms: number, pausedMs: number) {
  const back = RESUME_BACK.find(([after]) => pausedMs >= after)?.[1] ?? 0;
  const floor = map ? Math.max(0, timeOf(map, blockAt(map, ms)) - LEAD_MS) : 0;
  // A block about to start (within the lead-in) is already `blockAt`'s: don't go forward.
  return Math.min(ms, Math.max(ms - back, floor));
}
