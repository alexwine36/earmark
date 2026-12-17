import { expect, test } from "bun:test";
import type { BlockMap, State } from "@repo/bindings";
import {
  blockAt,
  chapterSpan,
  globalMs,
  listenStart,
  locate,
  readLanding,
  resumeAt,
  timedStep,
  timeOf,
} from "./sync";

// Guessed blocks carry their bound from the server: the anchors around them.
const block = (state: State, startMs: number | null, i: number) => ({
  id: `b${i}`,
  state,
  startMs,
  ...(state === "guessed" && {
    earlyMs: 10_200,
    between: [1, 4] as [number, number],
  }),
});
// Front matter, a sure block, two guessed, a sure block, then an unsynced tail.
const map: BlockMap = {
  blocks: (
    [
      ["unresolved", null],
      ["anchored", 10_000],
      ["guessed", 40_000],
      ["guessed", 70_000],
      ["anchored", 100_000],
      ["unresolved", null],
      ["unresolved", null],
    ] as const
  ).map(([s, t], i) => block(s, t, i)),
  anchors: [
    [10_200, 1],
    [100_300, 4],
  ],
};

test("global time maps to a file and back", () => {
  expect(locate([1000, 2000], 1500)).toEqual({ file: 1, offset: 500 });
  expect(locate([1000, 2000], 999)).toEqual({ file: 0, offset: 999 });
  // Past the end: clamped to the last file's end.
  expect(locate([1000, 2000], 5000)).toEqual({ file: 1, offset: 2000 });
  expect(globalMs([1000, 2000], 1, 500)).toBe(1500);
});

test("start time follows the block's state", () => {
  // Anchored: 1.5 s before the block.
  expect(listenStart(map, 1)).toEqual({ kind: "anchored", index: 1, ms: 8500 });
  // Guessed: early, but never more than 20 s early...
  expect(listenStart(map, 2)?.ms).toBe(20_000);
  expect(listenStart(map, 3)?.ms).toBe(50_000);
  // ...nor before the previous anchor.
  const near = structuredClone(map);
  near.blocks[2] = block("guessed", 15_000, 2);
  expect(listenStart(near, 2)?.ms).toBe(10_200);
  // Unresolved: the last sure block before it.
  expect(listenStart(map, 6)).toEqual({
    kind: "unresolved",
    index: 4,
    ms: 98_500,
  });
  // Nothing synced before it: no start.
  expect(listenStart(map, 0)).toBeNull();
});

test("block at time looks ahead by the lead-in", () => {
  expect(blockAt(map, 5000)).toBe(-1);
  expect(blockAt(map, 8500)).toBe(1);
  expect(blockAt(map, 69_000)).toBe(3);
  expect(blockAt(map, 500_000)).toBe(4);
});

test("landing in the reader shows how sure it is", () => {
  expect(readLanding(map, 20_000)).toEqual({
    kind: "anchored",
    index: 1,
    lo: 1,
    hi: 1,
  });
  // Guessed: the error range between the anchors.
  expect(readLanding(map, 50_000)).toEqual({
    kind: "guessed",
    index: 2,
    lo: 2,
    hi: 3,
  });
  // Past the last sure block into an unsynced stretch: land at the sure block.
  expect(readLanding(map, 500_000)?.kind).toBe("unresolved");
  expect(readLanding(map, 1000)).toBeNull();
});

test("chapter span runs from its first timed block to the next chapter's", () => {
  expect(chapterSpan([0, 1, 1, 1, 2, 2, 2], map, 2, 900_000)).toEqual([
    10_000, 100_000,
  ]);
  expect(chapterSpan([0, 1, 1, 1, 2, 2, 2], map, 5, 900_000)).toEqual([
    100_000, 900_000,
  ]);
});

test("a note printed at the end, timed at its reference, doesn't break time lookups", () => {
  const withNote = structuredClone(map);
  withNote.blocks.push(block("anchored", 40_000, 7));
  expect(blockAt(withNote, 500_000)).toBe(4);
  expect(blockAt(withNote, 69_000)).toBe(3);
  expect(chapterSpan([0, 1, 1, 1, 2, 2, 2, 3], withNote, 5, 900_000)).toEqual([
    100_000, 900_000,
  ]);
  // Its own start still lands on it.
  expect(listenStart(withNote, 7)?.ms).toBe(38_500);
});

test("block times step over untimed blocks", () => {
  expect(timeOf(map, 0)).toBe(0);
  expect(timeOf(map, 3)).toBe(70_000);
  expect(timeOf(map, 6)).toBe(100_000);
  expect(timeOf(null, 3)).toBe(0);
  expect(timedStep(map, 0, 1)).toBe(1);
  expect(timedStep(map, 4, 1)).toBe(4);
  expect(timedStep(map, 6, -1)).toBe(4);
  expect(timedStep(map, 1, -1)).toBe(1);
});

test("resuming goes back more the longer the pause, never before the block's start", () => {
  const min = 60_000;
  // Mid-block 4 (starts at 100 s, lead-in from 98.5 s).
  expect(resumeAt(map, 130_000, 9_000)).toBe(130_000);
  expect(resumeAt(map, 130_000, 10_000)).toBe(128_000);
  expect(resumeAt(map, 130_000, 5 * min)).toBe(125_000);
  expect(resumeAt(map, 130_000, 60 * min)).toBe(115_000);
  // Early in the block: back to its start (with the lead-in), not into the last one.
  expect(resumeAt(map, 104_000, 60 * min)).toBe(98_500);
  // Just before block 4's lead-in ends: block 4 is already playing, so no forward jump.
  expect(resumeAt(map, 99_000, 60 * min)).toBe(98_500);
  // Before that, still block 3 (from 70 s): the full step back.
  expect(resumeAt(map, 98_000, 60 * min)).toBe(83_000);
  // No map (an audiobook alone): only the start of the book stops it.
  expect(resumeAt(null, 104_000, 60 * min)).toBe(89_000);
  expect(resumeAt(null, 3_000, 60 * min)).toBe(0);
});
