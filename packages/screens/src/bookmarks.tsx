// Bookmarks: one control in the reader and the player that marks the place or unmarks it,
// and the list on the book page (docs/ux.md, "Bookmarks").
import type { AudioChapter, Bookmark, Mode, NewBookmark } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import { cn } from "@repo/ui/lib/utils";
import { Bookmark as BookmarkIcon, Pencil, X } from "lucide-react";
import { useRef, useState } from "react";
import { errorMessage } from "./account";
import type { OpenAt } from "./book-page";
import { placeOf } from "./chapters";
import type { BlockMap, ContentBlock, DataClient } from "./client";
import { clock } from "./player";
import { blockAt } from "./sync";

/** Without text, a place is a stretch of audio this long. */
export const TICK_MS = 10_000;

/**
 * The bookmark at block `i`, if there is one; without text, in the audio stretch `tick`
 * (the playhead over `TICK_MS`).
 */
export const bookmarkAt = (
  list: Bookmark[],
  blocks: ContentBlock[],
  map: BlockMap | null,
  i: number,
  tick: number,
) =>
  list.find((b) =>
    blocks.length
      ? bookmarkIndex(blocks, map, b) === i
      : Math.floor((b.ms ?? 0) / TICK_MS) === tick,
  );

/**
 * The block a bookmark is at: its own, or for one set in the audiobook before it was paired
 * with the ebook, the block its time maps to; -1 for none.
 */
export function bookmarkIndex(
  blocks: ContentBlock[],
  map: BlockMap | null,
  b: Bookmark,
) {
  const i = blocks.findIndex((x) => x.id === b.blockId);
  return i >= 0 || b.ms == null || !map ? i : blockAt(map, b.ms);
}

/**
 * Where a bookmark opens the book in `mode`: Read at its block; Listen at the time it was
 * set, or for one set while reading, at its block's start.
 */
export function bookmarkOpen(
  b: Bookmark,
  mode: Mode,
  blocks: ContentBlock[],
  map: BlockMap | null,
): OpenAt {
  const block = blocks[bookmarkIndex(blocks, map, b)]?.id;
  return mode === "listen" && b.ms != null ? { block, ms: b.ms } : { block };
}

/** The book's bookmarks, kept in step with the server; `error` says what failed last. */
export function useBookmarks(
  client: DataClient,
  bookId: string,
  initial: Bookmark[],
) {
  const [list, setList] = useState(initial);
  // A ref, not state: two taps before the next render must still see the first.
  const busy = useRef(false);
  const [error, setError] = useState<string>();
  /** Runs one change at a time, so a second tap can't act on what's no longer shown. */
  const change = async (f: () => Promise<(l: Bookmark[]) => Bookmark[]>) => {
    if (busy.current) return;
    busy.current = true;
    try {
      const next = await f();
      setList(next);
      setError(undefined);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      busy.current = false;
    }
  };
  const remove = (id: string) =>
    change(async () => {
      await client.removeBookmark(bookId, id);
      return (l) => l.filter((b) => b.id !== id);
    });
  return {
    list,
    error,
    /** Unmarks the place when `on` is its bookmark (`bookmarkAt`), else marks `here`. */
    toggle: (here: NewBookmark, on: Bookmark | undefined) =>
      on
        ? remove(on.id)
        : change(async () => {
            const made = await client.addBookmark(bookId, here);
            return (l) => [...l, made];
          }),
    setNote: (id: string, note: string) =>
      change(async () => {
        const changed = await client.setBookmarkNote(bookId, id, note);
        return (l) => l.map((b) => (b.id === id ? changed : b));
      }),
    remove,
  };
}

/** The reader's and the player's bookmark control: filled while the place is marked. */
export function BookmarkButton({
  on,
  onToggle,
}: {
  on: boolean;
  onToggle: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="icon-lg"
      aria-label="Bookmark"
      aria-pressed={on}
      onClick={onToggle}
    >
      <BookmarkIcon className={cn("size-5", on && "fill-current")} />
    </Button>
  );
}

/**
 * The book page's bookmarks, in book order: each with its chapter, the start of its
 * paragraph (or its time, without text) and its note. A tap opens the book there.
 */
export function BookmarkList({
  bookmarks,
  blocks,
  map,
  audioChapters,
  totalMs,
  onOpen,
}: {
  bookmarks: ReturnType<typeof useBookmarks>;
  blocks: ContentBlock[];
  map: BlockMap | null;
  audioChapters: AudioChapter[];
  totalMs: number;
  onOpen: (b: Bookmark) => void;
}) {
  const [editing, setEditing] = useState<string>();
  const rows = bookmarks.list
    .map((b) => {
      const i = bookmarkIndex(blocks, map, b);
      const ms = b.ms ?? 0;
      return {
        b,
        i,
        chapter: placeOf(blocks, map, audioChapters, i, ms, totalMs).chapter,
        snippet: blocks.length ? blocks[i]?.text : clock(ms),
      };
    })
    .sort((x, y) => x.i - y.i || (x.b.ms ?? -1) - (y.b.ms ?? -1));
  return (
    <section aria-labelledby="bookmarks">
      <h2 id="bookmarks" className="mb-1 flex gap-2 text-sm">
        <span className="font-semibold">Bookmarks</span>
        <span className="text-muted-foreground">{rows.length}</span>
      </h2>
      {bookmarks.error && (
        <p role="alert" className="text-sm text-destructive">
          {bookmarks.error}
        </p>
      )}
      <ol>
        {rows.map(({ b, chapter, snippet }) => (
          <li key={b.id} className="border-b py-1">
            <div className="flex items-start gap-1">
              <button
                type="button"
                onClick={() => onOpen(b)}
                className="min-w-0 flex-1 py-1.5 text-left text-sm transition-colors duration-150 outline-none hover:text-primary focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                <span className="block font-medium">
                  {chapter ?? "Bookmark"}
                </span>
                {snippet && (
                  <span className="line-clamp-2 font-reading text-muted-foreground">
                    {snippet}
                  </span>
                )}
                {b.note && editing !== b.id && (
                  <span className="mt-1 block">{b.note}</span>
                )}
              </button>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={b.note ? "Edit the note" : "Add a note"}
                onClick={() => setEditing(b.id)}
              >
                <Pencil />
              </Button>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label="Remove the bookmark"
                onClick={() => bookmarks.remove(b.id)}
              >
                <X />
              </Button>
            </div>
            {editing === b.id && (
              <form
                className="pb-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  const note = new FormData(e.currentTarget).get("note");
                  bookmarks.setNote(b.id, String(note ?? ""));
                  setEditing(undefined);
                }}
              >
                <Input
                  name="note"
                  aria-label="Note"
                  placeholder="A note, then Enter"
                  defaultValue={b.note ?? ""}
                  autoFocus
                  onKeyDown={(e) => {
                    if (e.key !== "Escape") return;
                    // A blur on the way out saves the note as it was.
                    e.currentTarget.value = b.note ?? "";
                    setEditing(undefined);
                  }}
                  onBlur={(e) =>
                    e.currentTarget.isConnected &&
                    e.currentTarget.form?.requestSubmit()
                  }
                />
              </form>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}
