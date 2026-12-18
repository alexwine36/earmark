// How books are put together from their files, and the user's say in it: the book page's
// review panel and Settings › Server › Library (docs/ux.md).
import type { Action, Decision, PairedBy } from "@repo/bindings";
import { BookCover } from "@repo/ui/components/book-cover";
import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import { BookOpen, ChevronDown, Headphones } from "lucide-react";
import { useCallback, useMemo, useState } from "react";
import { errorMessage } from "./account";
import {
  cover,
  type DataClient,
  type LibraryBook,
  type ReviewAction,
} from "./client";
import { ReviewDot } from "./library";
import { FILTERS, formats, shelf, shortPaths } from "./library-state";
import { LoadFailed, type Reach } from "./load-failed";
import { useRetry } from "./retry";
import { Section } from "./section";

/** Why the ebook and audiobook are one book, after "Paired by". */
export const PAIRED_BY: Record<PairedBy, string> = {
  identifier: "ISBN or ASIN",
  series: "series and number",
  titleAndAuthor: "title and author",
  manual: "hand",
};

export type ReviewExtra = { key?: string; with?: string; withSeen?: string[] };

/** The keys of the book's copies as shown: a review's `seen`, or `withSeen`. */
export const seenOf = (b: LibraryBook) => b.match.sources.map((s) => s.key);

/**
 * A book's copies, each with its path from the folder they share, and what can be done
 * with it: take it out of the book, or use it over the other copies of its format.
 */
export function Copies({
  book,
  busy,
  onAct,
}: {
  book: LibraryBook;
  busy: boolean;
  onAct: (action: ReviewAction, extra: ReviewExtra) => void;
}) {
  const { sources } = book.match;
  const paths = shortPaths(sources.map((s) => s.key));
  return (
    <ul className="space-y-2">
      {sources.map((s, n) => {
        const Icon = s.format === "ebook" ? BookOpen : Headphones;
        return (
          <li key={s.key} className="rounded-md bg-background/70 p-3 text-sm">
            <div className="flex items-start gap-2">
              <Icon aria-hidden className="mt-0.5 size-4 shrink-0" />
              <div className="min-w-0 flex-1">
                <div className="font-medium">
                  {s.title} · {s.author}
                </div>
                <div
                  title={s.key}
                  className="break-all text-xs text-muted-foreground"
                >
                  {paths[n]}
                </div>
                {!s.inUse && (
                  <div className="text-xs text-muted-foreground">Not used</div>
                )}
              </div>
              {/* Any copy but a book's only one: with others of its format it leaves them,
                  else it leaves the other format. */}
              {sources.length > 1 && (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={() => onAct("split", { key: s.key })}
                >
                  Not this book
                </Button>
              )}
              {!s.inUse && (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={() => onAct("choose", { key: s.key })}
                >
                  Use this copy
                </Button>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}

/** Picks another book from `books` and does `button` with it, as shown. */
export function PickBook({
  books,
  label,
  placeholder,
  button,
  busy,
  onPick,
}: {
  books: LibraryBook[];
  label: string;
  placeholder: string;
  button: string;
  busy: boolean;
  onPick: (other: ReviewExtra) => void;
}) {
  const [pick, setPick] = useState("");
  const other = books.find((b) => b.id === pick);
  if (!books.length) return null;
  return (
    <div className="mt-3 flex items-center gap-2 text-sm">
      <label className="flex min-w-0 flex-1 items-center gap-2">
        <span className="shrink-0">{label}</span>
        <select
          value={pick}
          onChange={(e) => setPick(e.target.value)}
          className="min-w-0 flex-1 rounded-md border bg-background px-2 py-1.5"
        >
          <option value="">{placeholder}</option>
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
        disabled={busy || !other}
        onClick={() =>
          other && onPick({ with: other.id, withSeen: seenOf(other) })
        }
      >
        {button}
      </Button>
    </div>
  );
}

/** What the user did, in words: the button they used. */
const DECIDED: Record<ReviewAction, string> = {
  confirm: "Looks right",
  split: "Not this book",
  choose: "Use this copy",
  pair: "Paired",
  join: "Joined",
};
const keysOf = (d: Decision) =>
  d.kind === "pair"
    ? [d.ebook, d.audiobook]
    : d.kind === "keep"
      ? [d.keep, ...d.over]
      : [d.a, d.b];

/**
 * Settings › Server › Library: every book with how it was put together, to split, join,
 * confirm, choose a copy of or sync again, and the user's decisions, each with Undo.
 */
export function LibraryMatches({
  client,
  review = false,
  server,
  iPhone,
}: {
  client: DataClient;
  /** Start with only the books that need review. */
  review?: boolean;
} & Reach) {
  const [books, setBooks] = useState<LibraryBook[]>();
  const [decisions, setDecisions] = useState<Action[]>([]);
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState<string>();
  // The book whose Sync again is waiting to be confirmed.
  const [resync, setResync] = useState<string>();
  const [search, setSearch] = useState("");
  const [onlyReview, setOnlyReview] = useState(review);

  const load = useCallback(
    () =>
      Promise.all([client.listBooks(), client.decisions()]).then(([b, d]) => {
        setBooks(b);
        setDecisions(d);
      }),
    [client],
  );
  const loaded = useRetry(load);

  /** Does `change`, then shows the library as it is now, saying why if it failed. */
  const run = async (change: () => Promise<unknown>) => {
    setBusy(true);
    setError(undefined);
    try {
      await change();
    } catch (e) {
      setError(
        `Couldn't save that (${errorMessage(e)}). Here's the library as it is now.`,
      );
    }
    await load().catch((e: unknown) =>
      setError(`Couldn't load the library: ${errorMessage(e)}`),
    );
    setBusy(false);
  };
  const act = (b: LibraryBook, action: ReviewAction, extra = {}) =>
    run(() => client.review(b.id, action, { seen: seenOf(b), ...extra }));

  // Every keystroke shows a new search: the shelf is worked out only when it changes.
  const shown = useMemo(
    () =>
      books && shelf(books, onlyReview ? "needsReview" : "", "title", search),
    [books, onlyReview, search],
  );
  if (!books || !shown)
    return loaded.failed ? (
      <LoadFailed
        error={loaded.failed.error}
        server={server}
        iPhone={iPhone}
        trying={loaded.trying}
        onRetry={loaded.retry}
      />
    ) : (
      <p className="text-muted-foreground">Loading…</p>
    );
  // Every decision's paths from the folder they all share.
  const keys = decisions.flatMap((a) => a.decisions.flatMap(keysOf));
  const short = new Map(shortPaths(keys).map((p, n) => [keys[n], p]));

  // The book each copy is part of now, to show a decision by its books.
  const bookOf = new Map(
    books.flatMap((b) => b.match.sources.map((s) => [s.key, b] as const)),
  );

  return (
    <>
      <p className="text-sm text-muted-foreground">
        How the server put each book together from its files. Fix a wrong match
        here; what you decide stays through every library scan.
      </p>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <div className="space-y-3">
        <Input
          type="search"
          aria-label="Search the library"
          placeholder="Search title or author"
          enterKeyHint="search"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
        <ToggleGroup
          type="single"
          aria-label="Filter"
          value={onlyReview ? "needsReview" : ""}
          onValueChange={(v) => setOnlyReview(v === "needsReview")}
          className="flex"
        >
          <ToggleGroupItem value="needsReview" className="h-8 rounded-full">
            <ReviewDot />
            Needs review
          </ToggleGroupItem>
        </ToggleGroup>
        <p aria-live="polite" className="text-sm text-muted-foreground">
          {shown.length > 0
            ? `${shown.length} ${shown.length === 1 ? "book" : "books"}`
            : books.length === 0
              ? "No books yet. They show here once the server finds them in the library folders."
              : onlyReview && !search.trim()
                ? `${FILTERS.needsReview.empty} Every book is matched.`
                : "No books match."}
        </p>
        <ul className="divide-y rounded-lg border empty:hidden">
          {shown.map((b) => (
            <li key={b.id}>
              <button
                type="button"
                aria-expanded={open === b.id}
                aria-controls={`book-${b.id}`}
                onClick={() => setOpen(open === b.id ? undefined : b.id)}
                className="flex w-full items-start gap-2 px-4 py-3 text-left hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
              >
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">{b.title}</span>
                  <span className="block text-sm text-muted-foreground">
                    {b.author}
                    {b.match.by && ` · Paired by ${PAIRED_BY[b.match.by]}`}
                  </span>
                </span>
                {b.match.state === "needsReview" && (
                  <span className="mt-2 flex items-center gap-1.5 text-xs">
                    <ReviewDot />
                    Needs review
                  </span>
                )}
              </button>
              {open === b.id && (
                <div id={`book-${b.id}`} className="space-y-3 px-4 pb-4">
                  {b.match.reasons.length > 0 && (
                    <ul className="list-disc pl-5 text-sm">
                      {b.match.reasons.map((r) => (
                        <li key={r}>{r}</li>
                      ))}
                    </ul>
                  )}
                  <Copies
                    book={b}
                    busy={busy}
                    onAct={(action, extra) => act(b, action, extra)}
                  />
                  <PickBook
                    books={books.filter((x) => x.id !== b.id)}
                    label="Join with"
                    placeholder="another book…"
                    button="Join"
                    busy={busy}
                    onPick={(other) => act(b, "join", other)}
                  />
                  {b.match.state === "needsReview" && (
                    <Button disabled={busy} onClick={() => act(b, "confirm")}>
                      Looks right
                    </Button>
                  )}
                  {/* Any synced book, not only a failed one (the book page's rule): one
                      synced before processing improved can be run again. */}
                  {formats(b).ebook &&
                    formats(b).audiobook &&
                    b.match.state !== "needsReview" &&
                    (resync === b.id ? (
                      <div className="text-sm">
                        <p>
                          This starts the sync over. The book keeps its current
                          sync until the new run finishes.
                        </p>
                        <div className="mt-2 flex gap-2">
                          <Button
                            size="sm"
                            disabled={busy}
                            onClick={() => {
                              setResync(undefined);
                              run(() => client.process(b.id));
                            }}
                          >
                            Sync again
                          </Button>
                          <Button
                            size="sm"
                            variant="outline"
                            disabled={busy}
                            onClick={() => setResync(undefined)}
                          >
                            Cancel
                          </Button>
                        </div>
                      </div>
                    ) : (
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={busy}
                        onClick={() => setResync(b.id)}
                      >
                        Sync again
                      </Button>
                    ))}
                </div>
              )}
            </li>
          ))}
        </ul>
      </div>
      <Section id="decisions" title="Your decisions">
        {decisions.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            None yet. What you pair, split, join or choose shows here, and stays
            that way after every library scan.
          </p>
        ) : (
          <ul className="divide-y rounded-lg border">
            {decisions.map((action) => {
              // One row per action: what it did, and every copy it was about.
              const what = DECIDED[action.kind];
              const keys = [...new Set(action.decisions.flatMap(keysOf))];
              const about = [
                ...new Set(keys.flatMap((k) => bookOf.get(k) ?? [])),
              ];
              // Copies no book holds any more (their files are gone) show as paths, never folded.
              const lost = keys.filter((k) => !bookOf.has(k));
              const path = (k: string) => short.get(k) ?? k;
              const files = (ks: string[]) =>
                ks.map((k) => (
                  <div
                    key={k}
                    className="break-all text-xs text-muted-foreground"
                  >
                    {path(k)}
                  </div>
                ));
              const names = [...about.map((b) => b.title), ...lost.map(path)];
              return (
                <li
                  key={JSON.stringify(action)}
                  className="flex items-start gap-3 px-4 py-3"
                >
                  <div className="min-w-0 flex-1 space-y-2 text-sm">
                    <div className="font-medium">{what}</div>
                    {about.map((b) => (
                      <div key={b.id} className="flex items-center gap-3">
                        <BookCover
                          title={b.title}
                          author={b.author}
                          src={cover(client, b, "grid")}
                          className="w-8 shrink-0"
                        />
                        <div className="min-w-0">
                          <div className="truncate">{b.title}</div>
                          <div className="truncate text-xs text-muted-foreground">
                            {b.author}
                          </div>
                        </div>
                      </div>
                    ))}
                    {files(lost)}
                    {/* The book page's Chapters fold, smaller. */}
                    {about.length > 0 && (
                      <details className="group">
                        <summary className="inline-flex cursor-pointer list-none items-center gap-1 text-xs text-muted-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 [&::-webkit-details-marker]:hidden">
                          Files
                          <ChevronDown
                            aria-hidden
                            className="size-3.5 transition-transform duration-150 group-open:rotate-180"
                          />
                        </summary>
                        {files(keys.filter((k) => bookOf.has(k)))}
                      </details>
                    )}
                  </div>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={busy}
                    aria-label={`Undo: ${what} ${names.join(", ")}`}
                    onClick={() => run(() => client.undo(action))}
                  >
                    Undo
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
      </Section>
    </>
  );
}
