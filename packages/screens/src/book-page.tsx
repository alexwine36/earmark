import type { Mode, State } from "@repo/bindings";
import { BookCover } from "@repo/ui/components/book-cover";
import { Button } from "@repo/ui/components/button";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@repo/ui/components/sheet";
import { cn } from "@repo/ui/lib/utils";
import { ArrowLeft, ChevronDown } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { isAdmin, useAuth, useLoaded } from "./account";
import { tintStyle, useTint } from "./appearance";
import { startIndex } from "./book-state";
import { BookmarkList, bookmarkOpen, useBookmarks } from "./bookmarks";
import {
  abridged,
  audioChapterAt,
  chapters,
  placeOf,
  placeWords,
  syncOf,
} from "./chapters";
import type {
  DataClient,
  LibraryBook,
  LoadedBook,
  ReviewAction,
} from "./client";
import { cover, loadBook } from "./client";
import { BookStatus, ReadListen, ReviewDot } from "./library";
import {
  coverProgress,
  formats,
  seriesLabel,
  seriesRow,
} from "./library-state";
import { LoadFailed, type Reach } from "./load-failed";
import {
  Copies,
  PAIRED_BY,
  PickBook,
  type ReviewExtra,
  seenOf,
} from "./matches";
import { useRetry } from "./retry";

/** Where to open the book instead of the saved position: a chapter's start, a bookmark. */
export type OpenAt = { block?: string; ms?: number };

/** Where the reader opens: in Listen or not, at a block or an audio time. */
export type Opening = OpenAt & { mode?: "listen" };

/** Opening in `mode`, at `at` if given. */
export const opening = (mode: Mode, at?: OpenAt): Opening => ({
  ...(mode === "listen" && { mode }),
  ...at,
});

/** An opening once the book has opened where it said: the mode stays, the place goes. */
export const spent = ({ mode }: Opening): Opening => (mode ? { mode } : {});

/**
 * The book page (docs/ux.md): cover and title, Read / Listen, synopsis, review, sync map,
 * chapters.
 */
export function BookPage({
  client,
  bookId,
  onOpen,
  onBook,
  onBack,
  server,
  iPhone,
}: {
  client: DataClient;
  bookId: string;
  /** Opens the reader (`read`) or the player (`listen`), at the position or at `at`. */
  onOpen: (mode: Mode, at?: OpenAt) => void;
  /** Shows another book's page: where this book's files went after a review. */
  onBook: (id: string) => void;
  onBack: () => void;
} & Reach) {
  // Changing the library (review, Sync again) is an admin's: shown once the server says.
  const admin = isAdmin(useAuth(client));
  const [data, setData] = useState<LoadedBook>();
  const [error, setError] = useState<string>();
  // The book on show, none once unmounted: a load lands only on the book it's for.
  const shown = useRef<string | null>(bookId);
  useEffect(() => {
    shown.current = bookId;
    return () => {
      shown.current = null;
    };
  }, [bookId]);

  /** Loads the book, onto the page if it's still the one on show. */
  const open = useCallback(async () => {
    const loaded = await loadBook(client, bookId);
    if (shown.current === bookId) setData(loaded);
  }, [client, bookId]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: another book clears the page
  useEffect(() => {
    // Another book: nothing of the last one shows while it loads.
    setData(undefined);
    setError(undefined);
  }, [bookId]);
  const opened = useRetry(open);

  /** Loads the book again; a failure keeps what's shown and says so. */
  const load = useCallback(async () => {
    try {
      await open();
      setError(undefined);
    } catch (e) {
      if (shown.current === bookId) setError(String(e));
    }
  }, [open, bookId]);

  /** Takes a review action; done once the page shows the outcome. */
  const review = async (action: ReviewAction, extra: ReviewExtra = {}) => {
    if (!data) return;
    const { id } = data.book;
    try {
      const now = await client.review(id, action, {
        seen: seenOf(data.book),
        ...extra,
      });
      if (now !== id) {
        // The files moved to another book: show Loading, not this book's panel, until it's up.
        setData(undefined);
        return onBook(now);
      }
    } catch (e) {
      // A 409: the library changed since this was shown. Show it as it is now, and say so
      // (after load(), which clears errors).
      await load();
      if (shown.current === id)
        setError(`Couldn't save that (${e}). Here's the book as it is now.`);
      return;
    }
    await load();
  };

  /** Processes the book again; done once the page shows it queued. */
  const [syncing, setSyncing] = useState(false);
  const syncAgain = async () => {
    setSyncing(true);
    try {
      await client.process(bookId);
      await load();
    } catch (e) {
      if (shown.current === bookId) setError(`Couldn't sync again (${e}).`);
    } finally {
      setSyncing(false);
    }
  };

  /** A mark on the book (finished or not, not started); done once the page shows it. */
  const mark = async (change: () => Promise<void>) => {
    try {
      await change();
      await load();
    } catch (e) {
      if (shown.current === bookId) setError(`Couldn't save that (${e}).`);
    }
  };

  // The library, for "In this series"; without it the page shows the rest.
  const series = data?.book.series;
  const [library] = useLoaded(
    useCallback(
      async () => (series ? client.listBooks() : undefined),
      [client, series],
    ),
  );

  const tint = useTint(data?.book.tint);
  const back = (
    <Button
      variant="ghost"
      size="icon-lg"
      aria-label="Back to library"
      onClick={onBack}
    >
      <ArrowLeft />
    </Button>
  );

  if (!data)
    return (
      <main className="mx-auto max-w-3xl p-2">
        {back}
        {opened.failed ? (
          <div className="px-3">
            <LoadFailed
              error={opened.failed.error}
              server={server}
              iPhone={iPhone}
              trying={opened.trying}
              onRetry={opened.retry}
            />
          </div>
        ) : (
          <p className="px-3 text-muted-foreground">Loading…</p>
        )}
      </main>
    );

  const { book, blocks, map, position } = data;
  const f = formats(book);
  const totalMs = book.audioMs.reduce((a, b) => a + b, 0);
  const list = chapters(blocks, map);
  const sync = syncOf(list, totalMs);
  const at = startIndex(blocks, position?.blockId);
  const audio = book.audioChapters;
  const finished = book.finishedAt != null;
  const place = finished
    ? "Finished"
    : position
      ? placeWords(placeOf(blocks, map, audio, at, position.ms, totalMs))
      : "Not started";
  // The chapters to list: the text's, or an audiobook alone's own.
  const rows = blocks.length
    ? list.map((c) => ({
        title: c.title,
        state: c.state,
        nested: c.nested,
        open: () => onOpen("read", { block: blocks[c.first]?.id }),
      }))
    : audio.map((c) => ({
        title: c.title,
        state: undefined,
        nested: undefined,
        open: () => onOpen("listen", { ms: c.startMs }),
      }));
  // The row of the saved position (by index: two audio chapters can share a start).
  const here = !position
    ? -1
    : blocks.length
      ? list.findIndex((c) => c.first <= at && at <= c.last)
      : audioChapterAt(audio, position.ms);

  return (
    <main className="tint @container mx-auto max-w-3xl pb-10" style={tint}>
      <header className="bg-tint pb-6 text-tint-foreground">
        <div className="p-2">{back}</div>
        <div className="flex items-end gap-5 px-5">
          <BookCover
            title={book.title}
            author={book.author}
            src={cover(client, book, "page")}
            progress={coverProgress(book)}
            style={tintStyle(book.tint, true)}
            large
            className="w-32 @xl:w-40"
          />
          <div className="min-w-0 flex-1">
            <h1 className="font-reading text-2xl leading-tight">
              {book.title}
            </h1>
            {seriesLabel(book) && (
              <div className="mt-1 text-sm text-tint-muted-foreground">
                {seriesLabel(book)}
              </div>
            )}
            <div className="mt-1 text-tint-muted-foreground">{book.author}</div>
            {f.audiobook && book.narrator && (
              <div className="text-sm text-tint-muted-foreground">
                Narrated by {book.narrator}
              </div>
            )}
            <BookStatus
              book={book}
              className="mt-3 text-tint-muted-foreground"
            />
          </div>
        </div>
      </header>

      <div className="space-y-8 px-5 pt-5">
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <section aria-label="Read or listen">
          <p className="mb-2 flex flex-wrap gap-x-3 text-sm text-muted-foreground">
            <span className="mr-auto">{place}</span>
            <Marks
              client={client}
              bookId={bookId}
              finished={finished}
              opened={!!position}
              mark={mark}
            />
          </p>
          <ReadListen
            read={f.ebook ? () => onOpen("read") : undefined}
            listen={f.audiobook ? () => onOpen("listen") : undefined}
          />
        </section>

        {book.description && (
          <Synopsis key={book.description} text={book.description} />
        )}

        {library && (
          <InThisSeries
            client={client}
            // This book as just loaded: a mark on this page doesn't reload the library.
            row={seriesRow(
              library.map((b) => (b.id === book.id ? book : b)),
              book,
            )}
            current={book.id}
            onBook={onBook}
          />
        )}

        {admin && book.match.state === "needsReview" && (
          <ReviewPanel book={book} client={client} onReview={review} />
        )}

        {f.ebook && f.audiobook && (
          <section aria-labelledby="sync-map">
            <h2 id="sync-map" className="mb-2 text-sm font-semibold">
              Sync
            </h2>
            <SyncMap bar={sync.bar} />
            <p className="mt-2 text-sm text-muted-foreground">
              {sync.line}
              {book.status === "processing" && " · refining"}
            </p>
            {sync.note && (
              <p className="text-sm text-muted-foreground">{sync.note}</p>
            )}
            {abridged(map) && (
              <p className="text-sm text-muted-foreground">
                This audiobook is abridged, so the sync follows it loosely.
              </p>
            )}
            {book.match.by && (
              <p className="text-sm text-muted-foreground">
                Paired by {PAIRED_BY[book.match.by]}
              </p>
            )}
            {book.error && (
              <p role="status" className="mt-2 text-sm text-destructive">
                {book.error}
              </p>
            )}
            {/* Where processing failed: not on a partial sync that went fine, which would
                come out the same, nor where the server refuses (awaiting review). */}
            {admin &&
              (book.status === "needsAttention" ||
                (book.status === "ready" && book.jobs.failed > 0)) &&
              book.match.state !== "needsReview" && (
                <Button
                  variant="outline"
                  size="sm"
                  className="mt-3"
                  disabled={syncing}
                  onClick={syncAgain}
                >
                  Sync again
                </Button>
              )}
          </section>
        )}

        <Bookmarks
          data={data}
          client={client}
          // The mode the book was last in, where it has that format.
          mode={
            !f.ebook || (f.audiobook && position?.mode === "listen")
              ? "listen"
              : "read"
          }
          totalMs={totalMs}
          onOpen={onOpen}
        />

        {rows.length > 0 && (
          // Folded under the synopsis; open once started, to show where the book is up to.
          // The heading sits outside the toggle, whose contents a screen reader flattens.
          <section aria-labelledby="chapters">
            <h2 id="chapters" className="sr-only">
              Chapters
            </h2>
            <details open={!!position} className="group">
              <summary className="flex cursor-pointer list-none items-center gap-2 py-1 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 [&::-webkit-details-marker]:hidden">
                <span className="font-semibold">Chapters</span>
                <span className="text-muted-foreground">{rows.length}</span>
                <ChevronDown
                  aria-hidden
                  className="ml-auto size-4 text-muted-foreground transition-transform duration-150 group-open:rotate-180"
                />
              </summary>
              <ol>
                {rows.map((c, k) => (
                  <li
                    // biome-ignore lint/suspicious/noArrayIndexKey: the list is fixed per book
                    key={k}
                    className={cn(
                      "border-b",
                      c.nested && "pl-5 text-muted-foreground",
                    )}
                  >
                    <button
                      type="button"
                      onClick={c.open}
                      aria-current={k === here || undefined}
                      className="flex w-full items-center gap-3 py-2.5 text-left text-sm transition-colors duration-150 outline-none hover:text-primary focus-visible:ring-[3px] focus-visible:ring-ring/50 aria-[current]:font-semibold aria-[current]:text-primary"
                    >
                      <span className="flex-1">{c.title}</span>
                      {c.state && (
                        <span
                          className={cn(
                            "size-2 rounded-full",
                            STATE_FILL[c.state],
                          )}
                        />
                      )}
                    </button>
                  </li>
                ))}
              </ol>
            </details>
          </section>
        )}
      </div>
    </main>
  );
}

/** The series' books in the library, in order; a number it lacks is a quiet line (#72). */
function InThisSeries({
  client,
  row,
  current,
  onBook,
}: {
  client: DataClient;
  row: ReturnType<typeof seriesRow>;
  current: string;
  onBook: (id: string) => void;
}) {
  // The book alone, with nothing missing before it: nothing to show.
  if (row.length < 2) return null;
  return (
    <section aria-labelledby="in-series">
      <h2 id="in-series" className="mb-2 text-sm font-semibold">
        In this series
      </h2>
      <ol className="-mx-5 flex gap-3 overflow-x-auto px-5">
        {row.map((b) =>
          Array.isArray(b) ? (
            <li
              key={`missing-${b[0]}`}
              className="w-20 shrink-0 self-center text-center text-xs text-muted-foreground"
            >
              #{b[0]}
              {b[1] > b[0] && `–${b[1]}`} not in library
            </li>
          ) : (
            <li key={b.id} className="w-20 shrink-0">
              <button
                type="button"
                onClick={() => onBook(b.id)}
                aria-current={b.id === current || undefined}
                className="w-full rounded-md text-left text-xs outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 aria-[current]:font-semibold"
              >
                <BookCover
                  title={b.title}
                  author={b.author}
                  src={cover(client, b, "grid")}
                  progress={coverProgress(b)}
                  style={tintStyle(b.tint, true)}
                  className="w-full"
                />
                {b.seriesNumber && (
                  <div className="mt-1.5 text-muted-foreground">
                    #{b.seriesNumber}
                  </div>
                )}
                <div className="line-clamp-2 leading-snug">{b.title}</div>
              </button>
            </li>
          ),
        )}
      </ol>
    </section>
  );
}

/**
 * The marks at the end of the place line, small text buttons rather than controls to reach
 * for (docs/ux.md, Finished). "Mark as not started" forgets the place, so it asks first.
 */
function Marks({
  client,
  bookId,
  finished,
  opened,
  mark,
}: {
  client: DataClient;
  bookId: string;
  finished: boolean;
  opened: boolean;
  mark: (change: () => Promise<void>) => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState(false);
  const act = (change: () => Promise<void>) => {
    setBusy(true);
    setAsking(false);
    mark(change).finally(() => setBusy(false));
  };
  const quiet = (label: string, onClick: () => void) => (
    <Button
      variant="link"
      size="sm"
      className="h-auto px-0 text-muted-foreground"
      disabled={busy}
      onClick={onClick}
    >
      {label}
    </Button>
  );
  return (
    <>
      {quiet(finished ? "Mark as not finished" : "Mark as finished", () =>
        act(() => client.setFinished(bookId, !finished)),
      )}
      {(opened || finished) &&
        quiet("Mark as not started", () => setAsking(true))}
      <Sheet open={asking} onOpenChange={setAsking}>
        <SheetContent
          side="bottom"
          className="mx-auto max-w-xl rounded-t-2xl px-5 pt-5 pb-9"
        >
          <SheetTitle className="text-lg">Mark as not started?</SheetTitle>
          <SheetDescription>
            This forgets where you are in the book. Your bookmarks and listening
            speed stay.
          </SheetDescription>
          <div className="mt-4 flex justify-end gap-2">
            <Button variant="outline" onClick={() => setAsking(false)}>
              Cancel
            </Button>
            <Button onClick={() => act(() => client.forgetPosition(bookId))}>
              Mark as not started
            </Button>
          </div>
        </SheetContent>
      </Sheet>
    </>
  );
}

/** The book's bookmarks; a tap opens the book there in `mode`. */
function Bookmarks({
  data: { book, blocks, map, bookmarks },
  client,
  mode,
  totalMs,
  onOpen,
}: {
  data: LoadedBook;
  client: DataClient;
  mode: Mode;
  totalMs: number;
  onOpen: (mode: Mode, at?: OpenAt) => void;
}) {
  const marks = useBookmarks(client, book.id, bookmarks);
  return (
    <BookmarkList
      bookmarks={marks}
      blocks={blocks}
      map={map}
      audioChapters={book.audioChapters}
      totalMs={totalMs}
      onOpen={(b) => onOpen(...bookmarkOpen(b, mode, blocks, map))}
    />
  );
}

/** What the book is about: a few lines, and "More" for the rest when there's more. */
function Synopsis({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const [long, setLong] = useState(false);
  const ref = useRef<HTMLParagraphElement>(null);
  // Measured while clamped (open, nothing overflows), again on a resize (rotation) and once
  // the reading font has loaded: it swaps in after the first layout.
  useLayoutEffect(() => {
    const el = ref.current;
    if (open || !el) return;
    let live = true;
    const measure = () =>
      live && setLong(el.scrollHeight > el.clientHeight + 1);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    document.fonts?.ready.then(measure);
    return () => {
      live = false;
      ro.disconnect();
    };
  }, [open]);
  return (
    <section aria-label="About this book">
      <p
        ref={ref}
        className={cn(
          "font-reading leading-relaxed whitespace-pre-line",
          !open && "line-clamp-4",
        )}
      >
        {text}
      </p>
      {long && (
        <Button
          variant="link"
          size="sm"
          className="h-auto px-0"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {open ? "Less" : "More"}
        </Button>
      )}
    </section>
  );
}

const STATE_FILL: Record<State, string> = {
  anchored: "bg-sync-anchored",
  guessed: "bg-sync-guessed",
  unresolved:
    "bg-sync-unresolved bg-[repeating-linear-gradient(135deg,transparent_0_2px,rgb(0_0_0/0.18)_2px_4px)]",
};

/**
 * One thin strip for the narrated book, a segment per chapter as long as its text: synced,
 * close, or not yet.
 */
function SyncMap({ bar }: { bar: ReturnType<typeof syncOf>["bar"] }) {
  return (
    <div aria-hidden className="flex h-2 gap-px overflow-hidden rounded-full">
      {bar.map((c, n) => (
        <span
          // biome-ignore lint/suspicious/noArrayIndexKey: one per chapter, in order
          key={n}
          className={STATE_FILL[c.state ?? "unresolved"]}
          style={{ flexGrow: c.size }}
        />
      ))}
    </div>
  );
}

/** "Needs review": what the scan wasn't sure of, and the four ways to settle it. */
function ReviewPanel({
  book,
  client,
  onReview,
}: {
  book: LibraryBook;
  client: DataClient;
  onReview: (action: ReviewAction, extra?: ReviewExtra) => Promise<void>;
}) {
  // Until the page shows the outcome, so a second tap can't act on what's no longer shown.
  const [busy, setBusy] = useState(false);
  const { reasons } = book.match;
  const f = formats(book);

  const act = (action: ReviewAction, extra?: ReviewExtra) => {
    setBusy(true);
    onReview(action, extra).finally(() => setBusy(false));
  };

  return (
    <section
      aria-labelledby="needs-review"
      className="rounded-lg border border-warning/50 bg-warning/10 p-4"
    >
      <h2 id="needs-review" className="flex items-center gap-2 font-semibold">
        <ReviewDot />
        Needs review
      </h2>
      <p className="mt-1 text-sm text-muted-foreground">
        The library scan isn't sure these files go together. The book isn't
        processed until you decide.
      </p>
      {reasons.length > 0 && (
        <ul className="mt-2 list-disc pl-5 text-sm">
          {reasons.map((r) => (
            <li key={r}>{r}</li>
          ))}
        </ul>
      )}
      <div className="mt-3">
        <Copies book={book} busy={busy} onAct={act} />
      </div>
      {f.ebook !== f.audiobook && (
        <PairWith
          book={book}
          client={client}
          busy={busy}
          onPair={(other) => act("pair", other)}
        />
      )}
      <Button className="mt-4" disabled={busy} onClick={() => act("confirm")}>
        Looks right
      </Button>
    </section>
  );
}

/** Pairs a single-format book with a book of the other format. */
function PairWith({
  book,
  client,
  busy,
  onPair,
}: {
  book: LibraryBook;
  client: DataClient;
  busy: boolean;
  onPair: (other: ReviewExtra) => void;
}) {
  // The format this book lacks: pair it with a book that has only that one.
  const audiobook = !formats(book).audiobook;
  const [books, setBooks] = useState<LibraryBook[]>([]);
  useEffect(() => {
    let live = true;
    const alone = (x: LibraryBook) => {
      const g = formats(x);
      return g.audiobook === audiobook && g.ebook !== audiobook;
    };
    // Without the list there's nothing to pair with; the rest of the panel still works.
    client.listBooks().then(
      (b) => live && setBooks(b.filter(alone)),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [client, audiobook]);
  return (
    <PickBook
      books={books}
      label="Pair with"
      placeholder={audiobook ? "an audiobook…" : "an ebook…"}
      button="Pair"
      busy={busy}
      onPick={onPair}
    />
  );
}
