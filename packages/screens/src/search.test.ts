import { expect, test } from "bun:test";
import { toc } from "./book-state";
import { mockBook } from "./mock-client";
import { placeHits } from "./search";

test("hits go to their block in reading order, under its chapter; unknown blocks drop", () => {
  const blocks = mockBook.content;
  const hit = (i: number) => ({
    blockId: blocks[i]?.id ?? "gone",
    before: "",
    hit: "x",
    after: "",
  });
  const placed = placeHits(blocks, toc(blocks), [hit(12), hit(-1), hit(1)]);
  expect(placed.map((p) => [p.i, p.chapter])).toEqual([
    [12, "II. The Open Road"],
    [1, "I. The River Bank"],
  ]);
});
