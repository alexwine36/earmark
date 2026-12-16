import { expect, test } from "bun:test";
import { startIndex } from "@repo/screens/book-state";
import { mockBook } from "@repo/screens/mock-client";
import { openSearch } from "./routes/books.$id.index";
import { Route, spent } from "./routes/books.$id.read";

const validate = Route.options.validateSearch as (s: object) => {
  mode?: "listen";
  block?: string;
  ms?: number;
};

test("a chapter link, once opened, keeps the mode and drops where to open", () => {
  const search = validate({ mode: "listen", block: "b", ms: 5 });
  expect(search).toEqual({ mode: "listen", block: "b", ms: 5 });
  expect(spent(search)).toEqual({ mode: "listen" });
  expect(spent({ block: "b" })).toEqual({});
});

test("a tapped chapter reaches the reader, which opens there and not at the saved position", () => {
  const blocks = mockBook.content;
  const saved = blocks[2]?.id;
  const chapter = blocks.findIndex((b) => b.text === "II. The Open Road");
  // Through the URL, as the browser carries it from the book page to the reader.
  const sent = openSearch("read", { block: blocks[chapter]?.id });
  const url = new URLSearchParams(sent as Record<string, string>);
  const search = validate(Object.fromEntries(url));
  expect(search.mode).toBeUndefined();
  expect(startIndex(blocks, search.block, saved)).toBe(chapter);
  // An audiobook alone: the player, at the chapter's start.
  expect(validate(openSearch("listen", { ms: 1_200_000 }))).toEqual({
    mode: "listen",
    ms: 1_200_000,
  });
});
