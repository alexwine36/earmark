import type { Mode, State } from "@repo/bindings";
import { BookCover } from "@repo/ui/components/book-cover";
import { Button } from "@repo/ui/components/button";
import { StatusLine } from "@repo/ui/components/status-line";
import { cn } from "@repo/ui/lib/utils";
import { ArrowLeft, BookOpen, Headphones } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useTint } from "./appearance";
import { startIndex } from "./book-state";
import { chapters, positionWords, syncedThrough } from "./chapters";
import type {
  BlockMap,
  BookDetail,
  ContentBlock,
  DataClient,
  LibraryBook,
  Position,
} from "./client";
import { statusLine } from "./client";
import { cover, ReadListen } from "./library";
import { formats } from "./library-state";

type Loaded = {
  book: BookDetail;
  blocks: ContentBlock[];
  map: BlockMap | null;
  position: Position | null;
};

/** The book page (docs/ux.md): cover and title, Read / Listen, review, sync map, chapters. */
export function BookPage({
  client,
  bookId,
  onOpen,
  onBack,
}: {
  client: DataClient;
  bookId: string;
  /** Opens the reader (`read`) or the player (`listen`). */
  onOpen: (mode: Mode) => void;
  onBack: () => void;
}) {
  const [data, setData] = useState<Loaded>();
  const [error, setError] = useState<string>();

  const load = useCallback(async () => {
    const book = await client.getBook(bookId);
    // An audiobook alone has no text, so no chapters or map.
    const text = formats(book).ebook;
    const [blocks, map, position] = await Promise.all([
      text ? client.getContent(bookId) : [],
      text ? client.getMap(bookId) : null,
      client.getPosition(bookId),
    ]);
    return { book, blocks, map, position };
  }, [client, bookId]);

  const reload = useCallback(
    () => load().then(setData, (e: unknown) => setError(String(e))),
    [load],
  );

  useEffect(() => {
    let live = true;
    load().then(
      (d) => live && setData(d),
      (e: unknown) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [load]);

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

  if (error || !data)
    return (
      <main className="mx-auto max-w-3xl p-2">
        {back}
        {error ? (
          <p role="alert" className="px-3 text-destructive">
            Couldn't open this book: {error}
          </p>
        ) : (
          <p className="px-3 text-muted-foreground">Loading…</p>
        )}
      </main>
    );

  const { book, blocks, map, position } = data;
  const f = formats(book);
  const status = statusLine[book.status];
  const totalMs = book.audioMs.reduce((a, b) => a + b, 0);
  const list = chapters(blocks, map);
  const here = position && blocks[startIndex(blocks, position)]?.spine;

  return (
    <main className="tint @container mx-auto max-w-3xl pb-10" style={tint}>
      <header className="bg-tint pb-6 text-tint-foreground">
        <div className="p-2">{back}</div>
        <div className="flex items-end gap-5 px-5">
          <BookCover
            title={book.title}
            author={book.author}
            src={cover(client, book, "page")}
            progress={book.openedAt == null ? undefined : book.progress}
            large
            className="w-32 @xl:w-40"
          />
          <div className="min-w-0 flex-1">
            <h1 className="font-reading text-2xl leading-tight">
              {book.title}
            </h1>
            <div className="mt-1 text-tint-muted-foreground">{book.author}</div>
            <StatusLine
              dot={status.dot}
              className="mt-3 text-tint-muted-foreground"
            >
              {status.text}
              {book.status === "processing" && ` ${book.sync}%`}
            </StatusLine>
          </div>
        </div>
      </header>

      <div className="space-y-8 px-5 pt-5">
        <section aria-label="Read or listen">
          <p className="mb-2 text-sm text-muted-foreground">
            {positionWords(blocks, map, position, totalMs)}
          </p>
          <ReadListen
            read={f.ebook ? () => onOpen("read") : undefined}
            listen={book.audioMs.length ? () => onOpen("listen") : undefined}
          />
          {book.error && (
            <p role="alert" className="mt-3 text-sm text-destructive">
              {book.error}
            </p>
          )}
        </section>

        {book.match.state === "needsReview" && (
          <ReviewPanel book={book} client={client} onDone={reload} />
        )}

        {f.ebook && f.audiobook && (
          <section aria-labelledby="sync-map">
            <h2 id="sync-map" className="mb-2 text-sm font-semibold">
              Sync
            </h2>
            <SyncMap states={list.map((c) => c.state)} />
            <p className="mt-2 text-sm text-muted-foreground">
              {map
                ? `Synced through chapter ${syncedThrough(list)} of ${list.length}`
                : "Not synced yet"}
              {book.status === "processing" && " · refining"}
            </p>
          </section>
        )}

        {list.length > 0 && (
          // shortcut: chapters don't open the reader there yet; needs a start block on BookScreen.
          <section aria-labelledby="chapters">
            <h2 id="chapters" className="mb-1 text-sm font-semibold">
              Chapters
            </h2>
            <ol>
              {list.map((c) => {
                const current = c.spine === here;
                return (
                  <li
                    key={c.spine}
                    aria-current={current || undefined}
                    className={cn(
                      "flex items-center gap-3 border-b py-2.5 text-sm",
                      current && "font-semibold text-primary",
                    )}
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
                  </li>
                );
              })}
            </ol>
          </section>
        )}
      </div>
    </main>
  );
}

const STATE_FILL: Record<State, string> = {
  anchored: "bg-sync-anchored",
  guessed: "bg-sync-guessed",
  unresolved:
    "bg-sync-unresolved bg-[repeating-linear-gradient(135deg,transparent_0_2px,rgb(0_0_0/0.18)_2px_4px)]",
};

/** One thin strip for the whole book, a segment per chapter: synced, close, or not yet. */
function SyncMap({ states }: { states: (State | undefined)[] }) {
  return (
    <div aria-hidden className="flex h-2 gap-px overflow-hidden rounded-full">
      {states.map((s, n) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: one per chapter, in order
        <span key={n} className={cn("flex-1", STATE_FILL[s ?? "unresolved"])} />
      ))}
    </div>
  );
}

/** "Needs review": what the scan wasn't sure of, and the four ways to settle it. */
function ReviewPanel({
  book,
  client,
  onDone,
}: {
  book: LibraryBook;
  client: DataClient;
  onDone: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const { sources, reasons } = book.match;
  const seen = sources.map((s) => s.key);
  const inUse = sources.filter((s) => s.inUse);
  const single = !(formats(book).ebook && formats(book).audiobook);

  const act = (
    action: "confirm" | "split" | "choose" | "pair",
    extra: { key?: string; with?: string } = {},
  ) => {
    setBusy(true);
    setError(undefined);
    client.review(book.id, action, { seen, ...extra }).then(
      () => {
        setBusy(false);
        onDone();
      },
      (e: unknown) => {
        setBusy(false);
        // A 409: the library changed since this was shown. Show it as it is now.
        setError(`Couldn't save that (${e}). Here's the book as it is now.`);
        onDone();
      },
    );
  };

  return (
    <section
      aria-labelledby="needs-review"
      className="rounded-lg border border-warning/50 bg-warning/10 p-4"
    >
      <h2 id="needs-review" className="flex items-center gap-2 font-semibold">
        <span aria-hidden className="size-2 rounded-full bg-warning" />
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
      <ul className="mt-3 space-y-2">
        {sources.map((s) => {
          const Icon = s.format === "ebook" ? BookOpen : Headphones;
          return (
            <li key={s.key} className="rounded-md bg-background/70 p-3 text-sm">
              <div className="flex items-start gap-2">
                <Icon aria-hidden className="mt-0.5 size-4 shrink-0" />
                <div className="min-w-0 flex-1">
                  <div className="font-medium">
                    {s.title} · {s.author}
                  </div>
                  <div className="break-all text-xs text-muted-foreground">
                    {s.key}
                  </div>
                  {!s.inUse && (
                    <div className="text-xs text-muted-foreground">
                      Not used
                    </div>
                  )}
                </div>
                {s.inUse && inUse.length > 1 && (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={busy}
                    onClick={() => act("split", { key: s.key })}
                  >
                    Not this book
                  </Button>
                )}
                {!s.inUse && (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={busy}
                    onClick={() => act("choose", { key: s.key })}
                  >
                    Use this copy
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {single && (
        <PairWith
          book={book}
          client={client}
          busy={busy}
          onPair={(id) => act("pair", { with: id })}
        />
      )}
      <Button className="mt-4" disabled={busy} onClick={() => act("confirm")}>
        Looks right
      </Button>
      {error && (
        <p role="alert" className="mt-2 text-sm text-destructive">
          {error}
        </p>
      )}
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
  onPair: (id: string) => void;
}) {
  const other = book.status === "ebookOnly" ? "audiobookOnly" : "ebookOnly";
  const [books, setBooks] = useState<LibraryBook[]>([]);
  const [pick, setPick] = useState("");
  useEffect(() => {
    let live = true;
    // Without the list there's nothing to pair with; the rest of the panel still works.
    client.listBooks().then(
      (b) => live && setBooks(b.filter((x) => x.status === other)),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [client, other]);
  if (!books.length) return null;
  return (
    <div className="mt-3 flex items-center gap-2 text-sm">
      <label className="flex min-w-0 flex-1 items-center gap-2">
        <span className="shrink-0">Pair with</span>
        <select
          value={pick}
          onChange={(e) => setPick(e.target.value)}
          className="min-w-0 flex-1 rounded-md border bg-background px-2 py-1.5"
        >
          <option value="">
            {other === "audiobookOnly" ? "an audiobook…" : "an ebook…"}
          </option>
          {books.map((b) => (
            <option key={b.id} value={b.id}>
              {b.title} · {b.author}
            </option>
          ))}
        </select>
      </label>
      <Button
        variant="outline"
        size="sm"
        disabled={busy || !pick}
        onClick={() => onPair(pick)}
      >
        Pair
      </Button>
    </div>
  );
}
