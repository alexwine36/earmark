import type { Mode, ScanStatus } from "@repo/bindings";
import { BookCover } from "@repo/ui/components/book-cover";
import { BookRow } from "@repo/ui/components/book-row";
import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import { StatusLine } from "@repo/ui/components/status-line";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import { cn } from "@repo/ui/lib/utils";
import { BookOpen, ChevronDown, Headphones, Settings } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { errorMessage, isAdmin, useAuth } from "./account";
import { tintStyle, useAppearance, useTint } from "./appearance";
import { placeWords } from "./chapters";
import {
  cover,
  type DataClient,
  type Failure,
  failure,
  type LibraryBook,
  statusLine,
} from "./client";
import {
  continueBook,
  coverProgress,
  FILTERS,
  type Filter,
  formats,
  SORTS,
  type Sort,
  seriesLabel,
  shelf,
  upNext,
} from "./library-state";

type Props = {
  client: DataClient;
  /** Opens the reader (`read`) or the player (`listen`). */
  onOpen: (id: string, mode: Mode) => void;
  /** Opens the book page. */
  onBook: (id: string) => void;
  onSettings: () => void;
  /** Opens Settings › Server › Library at the books that need review (admins); none in the
   * mobile app, which has no Settings › Server. */
  onReview?: () => void;
  /** The filter chip that's on ("" for none), kept by the app: the web's is in the URL. */
  filter: Filter | "";
  onFilter: (filter: Filter | "") => void;
  /** The server's name (its host), to say which one can't be reached. */
  server?: string;
  /** In the iPhone app, where a denied Local Network permission looks like an unreachable
   * server and no retry fixes it. */
  iPhone?: boolean;
};

export function LibraryScreen({
  client,
  onOpen,
  onBook,
  onSettings,
  onReview,
  filter,
  onFilter,
  server,
  iPhone,
}: Props) {
  const [books, setBooks] = useState<LibraryBook[]>();
  const [scan, setScan] = useState<ScanStatus>();
  // Why the last try failed, and which try it was (0: the first), for the backoff.
  const [failed, setFailed] = useState<{ error: unknown; tries: number }>();
  const [tries, setTries] = useState(0);
  const [sort, setSort] = useState<Sort>("recent");
  const [search, setSearch] = useState("");
  const [{ librarySize: size }] = useAppearance();
  const admin = isAdmin(useAuth(client));

  useEffect(() => {
    let live = true;
    client.listBooks().then(
      (b) => {
        if (!live) return;
        setBooks(b);
        setFailed(undefined);
      },
      (error: unknown) => live && setFailed({ error, tries }),
    );
    // Health only explains an empty or stale library; failing to get it changes nothing.
    client.health().then(
      (h) => live && setScan(h.scan ?? undefined),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [client, tries]);

  // Tries again on its own: after 2, 4, 8… seconds (at most a minute), and at once when the
  // app comes back to the front or the network comes back. Signed out is for sign-in to fix.
  useEffect(() => {
    if (!failed || failure(failed.error) === "signedOut") return;
    const again = () => setTries(failed.tries + 1);
    // Hidden, it waits: coming back to the front tries at once.
    const timer = setTimeout(
      () => !document.hidden && again(),
      Math.min(2000 * 2 ** failed.tries, 60_000),
    );
    const shown = () => document.visibilityState === "visible" && again();
    window.addEventListener("online", again);
    document.addEventListener("visibilitychange", shown);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("online", again);
      document.removeEventListener("visibilitychange", shown);
    };
  }, [failed]);

  const frame = (
    body: ReactNode,
    current?: LibraryBook,
    after?: LibraryBook,
  ) => (
    <Frame
      client={client}
      book={current}
      after={after}
      onOpen={onOpen}
      onSettings={onSettings}
    >
      {body}
    </Frame>
  );

  if (failed)
    return frame(
      <LoadFailed
        error={failed.error}
        server={server}
        iPhone={iPhone}
        trying={tries > failed.tries}
        onRetry={() => setTries(failed.tries + 1)}
        onSettings={onSettings}
      />,
    );
  if (!books) return frame(<p className="text-muted-foreground">Loading…</p>);
  const notice = <ScanNotice scan={scan} />;
  if (books.length === 0)
    return frame(
      scan?.lastError || !scan?.lastSuccessAt ? (
        notice
      ) : (
        <p>Your library is empty.</p>
      ),
    );

  const shown = shelf(books, filter, sort, search);
  const up = upNext(books);
  const query = search.trim();
  // With a chip on, say so: it may be the chip that hides the book.
  const empty = !query
    ? filter && FILTERS[filter].empty
    : filter
      ? `Nothing in ${FILTERS[filter].label} matches “${query}”.`
      : `No books match “${query}”.`;
  return frame(
    <>
      {scan?.lastError && <div className="pb-5">{notice}</div>}
      <Input
        type="search"
        aria-label="Search the library"
        placeholder="Search title or author"
        enterKeyHint="search"
        value={search}
        onChange={(e) => setSearch(e.target.value)}
        className="mb-4"
      />
      <ToggleGroup
        type="single"
        aria-label="Filter"
        value={filter}
        onValueChange={(v) => onFilter(v as Filter | "")}
        // Beside the sidebar, its filters are these.
        className="-mx-5 flex gap-2 overflow-x-auto px-5 @5xl/shell:hidden"
      >
        {Object.entries(FILTERS).map(([k, f]) => (
          <ToggleGroupItem
            key={k}
            value={k}
            className="h-8 shrink-0 rounded-full"
          >
            {k === "needsReview" && <ReviewDot />}
            {f.label}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      {filter === "needsReview" &&
        admin &&
        onReview &&
        books.some(FILTERS.needsReview.keep) && (
          <button
            type="button"
            onClick={onReview}
            className="mt-3 text-sm underline underline-offset-2"
          >
            Fix matches in Settings › Server › Library
          </button>
        )}
      <div className="mt-4 flex items-center justify-between text-sm text-muted-foreground">
        <span aria-live="polite">
          {shown.length} {shown.length === 1 ? "book" : "books"}
        </span>
        <label className="flex items-center gap-1.5">
          Sort
          <select
            value={sort}
            onChange={(e) => setSort(e.target.value as Sort)}
            className="rounded-md bg-transparent py-1 font-medium text-foreground"
          >
            {Object.entries(SORTS).map(([k, s]) => (
              <option key={k} value={k}>
                {s.label}
              </option>
            ))}
          </select>
        </label>
      </div>
      {empty && shown.length === 0 ? (
        <p className="mt-6 text-muted-foreground">{empty}</p>
      ) : size === "list" ? (
        <ul aria-label="Library" className="-mx-5 mt-2">
          {shown.map((book) => (
            <BookRow
              key={book.id}
              title={book.title}
              series={seriesLabel(book)}
              author={book.author}
              cover={cover(client, book, "grid")}
              progress={coverProgress(book)}
              onOpen={() => onBook(book.id)}
              status={<BookStatus book={book} />}
            />
          ))}
        </ul>
      ) : (
        <ul
          aria-label="Library"
          className={cn(
            "mt-4 grid gap-x-3 gap-y-5",
            size === "large"
              ? "grid-cols-2 @xl:grid-cols-3 @3xl:grid-cols-4"
              : "grid-cols-3 @xl:grid-cols-4 @3xl:grid-cols-6",
          )}
        >
          {shown.map((book) => (
            <li key={book.id}>
              <button
                type="button"
                onClick={() => onBook(book.id)}
                className="w-full rounded-md text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                <div className="relative">
                  <BookCover
                    title={book.title}
                    author={book.author}
                    src={cover(client, book, "grid")}
                    progress={coverProgress(book)}
                    style={tintStyle(book.tint, true)}
                    large={size === "large"}
                    className="w-full"
                  />
                  {book.match.state === "needsReview" && (
                    <ReviewDot className="absolute top-1.5 right-1.5 size-2.5 ring-2 ring-black/25" />
                  )}
                </div>
                <div className="mt-2 line-clamp-2 text-sm leading-snug font-medium">
                  {book.title}
                  {book.match.state === "needsReview" && (
                    <span className="sr-only"> · Needs review</span>
                  )}
                </div>
                {seriesLabel(book) && (
                  <div className="truncate text-xs text-muted-foreground">
                    {seriesLabel(book)}
                  </div>
                )}
                <Formats book={book} />
              </button>
            </li>
          ))}
        </ul>
      )}
    </>,
    up?.book ?? continueBook(books),
    up?.after,
  );
}

/** The amber "needs review" dot. */
export function ReviewDot({ className }: { className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("size-2 shrink-0 rounded-full bg-warning", className)}
    />
  );
}

/** The library's chrome: the header (tinted from the Continue book's cover) and Settings. */
function Frame({
  client,
  book,
  after,
  onOpen,
  onSettings,
  children,
}: {
  client: DataClient;
  book?: LibraryBook;
  /** The finished book `book` is up next after. */
  after?: LibraryBook;
  onOpen: Props["onOpen"];
  onSettings: () => void;
  children: ReactNode;
}) {
  const tint = useTint(book?.tint);
  return (
    <main className="@container pb-8">
      {/* The tint runs the full width; what's on it keeps to the library's. */}
      <header
        className={cn(book && "tint bg-tint text-tint-foreground")}
        style={book && tint}
      >
        <div className="mx-auto flex max-w-5xl items-center justify-between py-2 pr-3 pl-5">
          <h1 className="text-lg font-semibold">Library</h1>
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label="Settings"
            onClick={onSettings}
            className="@5xl/shell:hidden"
          >
            <Settings />
          </Button>
        </div>
        {book && (
          <Continue client={client} book={book} after={after} onOpen={onOpen} />
        )}
      </header>
      <div className="mx-auto max-w-5xl px-5 pt-4">{children}</div>
    </main>
  );
}

function Continue({
  client,
  book,
  after,
  onOpen,
}: {
  client: DataClient;
  book: LibraryBook;
  after?: LibraryBook;
  onOpen: Props["onOpen"];
}) {
  const f = formats(book);
  return (
    <section
      aria-label="Continue"
      className="mx-auto flex max-w-5xl gap-4 px-5 pt-1 pb-5"
    >
      <BookCover
        title={book.title}
        author={book.author}
        src={cover(client, book, "grid")}
        progress={coverProgress(book)}
        style={tintStyle(book.tint, true)}
        className="w-24 @xl:w-28"
      />
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="text-xs font-medium text-tint-muted-foreground">
          {after ? "Up next" : "Continue"}
        </div>
        <h2 className="mt-0.5 line-clamp-2 font-reading text-xl leading-tight">
          {book.title}
        </h2>
        <div className="truncate text-sm text-tint-muted-foreground">
          {after
            ? seriesLabel(book)
            : book.place
              ? placeWords(book.place)
              : `${book.author} · ${book.progress}%`}
        </div>
        <ReadListen
          className="mt-auto pt-3"
          last={after?.mode}
          read={f.ebook ? () => onOpen(book.id, "read") : undefined}
          listen={f.audiobook ? () => onOpen(book.id, "listen") : undefined}
        />
      </div>
    </section>
  );
}

/**
 * The two equal buttons, on a tinted header: Listen in the cover's hue, or Read when `last`
 * says the reader read last. A format the book doesn't have is a quiet line in its place
 * ("the missing format is a quiet detail", ux.md).
 */
export function ReadListen({
  read,
  listen,
  last,
  className,
}: {
  read?: () => void;
  listen?: () => void;
  last?: Mode | null;
  className?: string;
}) {
  const loud = last === "read" ? "read" : "listen";
  const strong = (mode: Mode) =>
    mode === loud
      ? {
          variant: "default" as const,
          className:
            "bg-tint-button text-tint-button-foreground hover:bg-tint-button/90",
        }
      : { variant: "secondary" as const };
  const missing = (text: string) => (
    <p className="self-center text-center text-sm text-tint-muted-foreground">
      {text}
    </p>
  );
  return (
    <div className={cn("grid max-w-md grid-cols-2 gap-2", className)}>
      {read ? (
        <Button size="lg" onClick={read} {...strong("read")}>
          <BookOpen />
          Read
        </Button>
      ) : (
        missing("No ebook")
      )}
      {listen ? (
        <Button size="lg" onClick={listen} {...strong("listen")}>
          <Headphones />
          Listen
        </Button>
      ) : (
        missing("No audiobook")
      )}
    </div>
  );
}

/** The book and headphones icons: a missing format faded, the one used last in moss. */
function Formats({ book }: { book: LibraryBook }) {
  const f = formats(book);
  const icon = (has: boolean, mode: Mode) =>
    cn(
      "size-4",
      !has && "opacity-30",
      has && book.mode === mode && "text-primary",
    );
  return (
    <div className="mt-1 flex gap-1.5 text-muted-foreground">
      <BookOpen aria-hidden className={icon(f.ebook, "read")} />
      <Headphones aria-hidden className={icon(f.audiobook, "listen")} />
      <span className="sr-only">
        {f.ebook && f.audiobook
          ? "Ebook and audiobook"
          : f.ebook
            ? "Ebook"
            : "Audiobook"}
      </span>
    </div>
  );
}

/** A book's one status line (ux.md), e.g. "Readable · sync 41%", or "Needs review". */
export function BookStatus({
  book,
  className,
}: {
  book: LibraryBook;
  className?: string;
}) {
  if (book.match.state === "needsReview")
    return (
      <StatusLine dot="bg-warning" className={className}>
        Needs review
      </StatusLine>
    );
  const status = statusLine[book.status];
  return (
    <StatusLine dot={status.dot} className={className}>
      {status.text}
      {book.status === "processing" && ` ${book.sync}%`}
    </StatusLine>
  );
}

/** Why the library is empty or may be out of date: the scan failed, or hasn't finished yet. */
function ScanNotice({ scan }: { scan?: ScanStatus }) {
  if (scan?.lastError)
    return (
      <Alert
        title="The server couldn't read the library folders"
        hint={`${scan.lastSuccessAt ? "Showing the library from the last scan. " : ""}It tries again on its own. Details: ${scan.lastError}`}
      />
    );
  return (
    <p role="status" className="text-muted-foreground">
      Scanning your library…
    </p>
  );
}

/** Something went wrong: what, in a line, what to do (`hint`), and what can be done here. */
function Alert({
  title,
  hint,
  children,
}: {
  title: string;
  hint: string;
  children?: ReactNode;
}) {
  return (
    <div role="alert" className="rounded-lg border bg-muted p-3.5">
      <StatusLine dot="bg-destructive" className="font-medium text-foreground">
        {title}
      </StatusLine>
      <p className="mt-1 text-sm text-muted-foreground">{hint}</p>
      {children}
    </div>
  );
}

/** What each failure says, and what the reader can do about it. */
const FAILED: Record<Failure, { title: string; hint: string }> = {
  unreachable: {
    title: "Can't reach the server",
    hint: "Check that you're on the same network or VPN as the server, and that it's running. Earmark keeps trying. In Settings you can check the server's address.",
  },
  signedOut: {
    title: "You're signed out",
    hint: "Sign in again to see your library.",
  },
  server: {
    title: "The server ran into a problem",
    hint: "Earmark keeps trying. If it doesn't pass, an admin can check the server's log.",
  },
};

/** The library couldn't load: why, in plain words, what to do, and the error itself. */
function LoadFailed({
  error,
  server,
  iPhone,
  trying,
  onRetry,
  onSettings,
}: {
  error: unknown;
  server?: string;
  iPhone?: boolean;
  /** A try is on its way. */
  trying: boolean;
  onRetry: () => void;
  onSettings: () => void;
}) {
  const kind = failure(error);
  const { title, hint } = FAILED[kind];
  return (
    <Alert
      title={kind === "unreachable" && server ? `Can't reach ${server}` : title}
      hint={
        kind === "unreachable" && iPhone
          ? `${hint} If the server is on your home network, allow Earmark in the iPhone's Settings › Privacy & Security › Local Network.`
          : hint
      }
    >
      <div className="mt-3 flex gap-2">
        {kind !== "signedOut" && (
          <Button onClick={onRetry} disabled={trying}>
            {trying ? "Trying again…" : "Try again"}
          </Button>
        )}
        <Button variant="secondary" onClick={onSettings}>
          Open Settings
        </Button>
      </div>
      {/* The book page's Chapters fold, smaller. */}
      <details className="group mt-3">
        <summary className="inline-flex cursor-pointer list-none items-center gap-1 text-xs text-muted-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 [&::-webkit-details-marker]:hidden">
          Details
          <ChevronDown
            aria-hidden
            className="size-3.5 transition-transform duration-150 group-open:rotate-180"
          />
        </summary>
        <p className="mt-1 font-mono text-xs break-words text-muted-foreground">
          {errorMessage(error)}
        </p>
      </details>
    </Alert>
  );
}
