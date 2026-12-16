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

/** Without a block to go by, a bookmark this near the playhead marks the place. */
const NEAR_MS = 10_000;

/** The bookmark at block `i`, if there is one. */
export const bookmarkAt = (
  list: Bookmark[],
  blocks: ContentBlock[],
  map: BlockMap | null,
  i: number,
) => list.find((b) => bookmarkIndex(blocks, map, b) === i);

/**
 * Without a block to go by (an audiobook alone, or no map yet), the bookmark nearest `ms`,
 * within `NEAR_MS`; one set while reading has no time, so it's never here.
 */
export const bookmarkNear = (list: Bookmark[], ms: number) =>
  list
    .filter((b) => b.ms != null && Math.abs(b.ms - ms) <= NEAR_MS)
    .sort((x, y) => Math.abs((x.ms ?? 0) - ms) - Math.abs((y.ms ?? 0) - ms))[0];

/**
 * The block a bookmark is at: its own, or for one set in the audiobook before it was paired
 * with the ebook (or whose block a rescan took away), the block its time maps to; -1 for none.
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
 * Where a bookmark opens the book, and in which mode: Read at its block; Listen at the time
 * it was set, or for one set while reading, at its block's start. One with a time but no
 * block opens in Listen there.
 */
export function bookmarkOpen(
  b: Bookmark,
  mode: Mode,
  blocks: ContentBlock[],
  map: BlockMap | null,
): [Mode, OpenAt] {
  const block = blocks[bookmarkIndex(blocks, map, b)]?.id;
  if (b.ms == null) return [mode, { block }];
  return mode === "listen" || !block
    ? ["listen", { block, ms: b.ms }]
    : [mode, { block }];
}

/**
 * The list's rows in book order; one without a place sorts last. Without text, one set while
 * reading has nowhere to show (the EPUB failed to load).
 */
export function bookmarkRows(
  list: Bookmark[],
  blocks: ContentBlock[],
  map: BlockMap | null,
) {
  const key = (i: number) =>
    i >= 0 || !blocks.length ? i : Number.POSITIVE_INFINITY;
  return list
    .filter((b) => blocks.length || b.ms != null)
    .map((b) => ({ b, i: bookmarkIndex(blocks, map, b) }))
    .sort((x, y) => key(x.i) - key(y.i) || (x.b.ms ?? -1) - (y.b.ms ?? -1));
}

/** The book's bookmarks, kept in step with the server; `error` says what failed last. */
export function useBookmarks(
  client: DataClient,
  bookId: string,
  initial: Bookmark[],
) {
  const [list, setList] = useState(initial);
  const [error, setError] = useState<string>();
  // Refs, not state: a second tap before the next render must see what the first did.
  const latest = useRef(initial);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  /**
   * Runs changes one after another, each on the list the last one left, so every tap counts;
   * resolves whether it worked.
   */
  const change = (f: (l: Bookmark[]) => Promise<Bookmark[]>) => {
    const done = queue.current.then(async () => {
      try {
        latest.current = await f(latest.current);
        setList(latest.current);
        setError(undefined);
        return true;
      } catch (e) {
        setError(errorMessage(e));
        return false;
      }
    });
    queue.current = done;
    return done;
  };
  const remove = (id: string) =>
    change(async (l) => {
      await client.removeBookmark(bookId, id);
      return l.filter((b) => b.id !== id);
    });
  return {
    list,
    error,
    /** Unmarks the place when `find` finds its bookmark in the list as it then is, else marks `here`. */
    toggle: (
      here: NewBookmark,
      find: (l: Bookmark[]) => Bookmark | undefined,
    ) =>
      change(async (l) => {
        const on = find(l);
        if (on) {
          await client.removeBookmark(bookId, on.id);
          return l.filter((b) => b !== on);
        }
        return [...l, await client.addBookmark(bookId, here)];
      }),
    setNote: (id: string, note: string) =>
      change(async (l) => {
        const changed = await client.setBookmarkNote(bookId, id, note);
        return l.map((b) => (b.id === id ? changed : b));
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
  const rows = bookmarkRows(bookmarks.list, blocks, map).map(({ b, i }) => ({
    b,
    chapter: placeOf(blocks, map, audioChapters, i, b.ms ?? 0, totalMs).chapter,
    snippet: blocks[i]?.text ?? (b.ms == null ? undefined : clock(b.ms)),
  }));
  // Gone with the last one removed.
  if (!rows.length) return null;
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
                onSubmit={async (e) => {
                  e.preventDefault();
                  const note = new FormData(e.currentTarget).get("note");
                  // Kept open on a refusal (too long), with what was typed.
                  if (await bookmarks.setNote(b.id, String(note ?? "")))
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
