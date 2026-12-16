import { expect, mock, test } from "bun:test";
import { loadBook, statusLine } from "./client";
import { mockBook, mockClient } from "./mock-client";

test("statusLine uses ux.md's copy", () => {
  expect(statusLine.ebookOnly.text).toBe("Ebook");
  expect(statusLine.imported.dot).toBe("bg-success");
  // A word for the server's workings, not the reader's.
  expect(Object.values(statusLine).map((s) => s.text)).not.toContain(
    "Imported",
  );
});

test("an audiobook alone loads without text, and an unreadable EPUB with none", async () => {
  // The server's 404 for a book without an EPUB.
  const missing = mock(async () => {
    throw new Error("the server answered 404");
  });
  const detail = { ...mockBook.detail, status: "audiobookOnly" as const };
  const client = {
    ...mockClient(undefined, { ...mockBook, detail }),
    getContent: missing,
    getMap: missing,
  };
  expect(await loadBook(client, "a")).toMatchObject({ blocks: [], map: null });
  expect(missing).not.toHaveBeenCalled();
  // Both formats, but the EPUB can't be read: still a book to listen to.
  const both = { ...client, getBook: async () => mockBook.detail };
  expect(await loadBook(both, "a")).toMatchObject({ blocks: [], map: null });
});

test("a book opens without its bookmarks when they fail to load", async () => {
  const client = {
    ...mockClient(),
    bookmarks: async () => {
      throw new Error("the server answered 500");
    },
  };
  expect(await loadBook(client, "a")).toMatchObject({ bookmarks: [] });
});
