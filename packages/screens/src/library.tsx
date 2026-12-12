import type { Mode, ScanStatus } from "@repo/bindings";
import { BookRow } from "@repo/ui/components/book-row";
import { Button } from "@repo/ui/components/button";
import { Progress } from "@repo/ui/components/progress";
import { StatusLine } from "@repo/ui/components/status-line";
import { BookOpen, Headphones, Settings } from "lucide-react";
import { useEffect, useState } from "react";
import { type DataClient, type LibraryBook, statusLine } from "./client";

export function LibraryScreen({
  client,
  onOpen,
  onSettings,
}: {
  client: DataClient;
  onOpen: (id: string, mode: Mode) => void;
  onSettings: () => void;
}) {
  const [books, setBooks] = useState<LibraryBook[]>();
  const [scan, setScan] = useState<ScanStatus>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    let live = true;
    client.listBooks().then(
      (b) => live && setBooks(b),
      (e: unknown) => live && setError(String(e)),
    );
    // Health only explains an empty or stale library; failing to get it changes nothing.
    client.health().then(
      (h) => live && setScan(h.scan),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [client]);

  if (error)
    return (
      <p role="alert" className="p-5 text-destructive">
        Couldn't load your library: {error}
      </p>
    );
  if (!books) return <p className="p-5 text-muted-foreground">Loading…</p>;
  const notice = <ScanNotice scan={scan} />;
  const [current, ...rest] = books;
  if (!current)
    return (
      <main className="mx-auto max-w-xl p-5">
        {scan?.lastError || !scan?.lastSuccessAt ? (
          notice
        ) : (
          <p>Your library is empty.</p>
        )}
      </main>
    );

  return (
    <main className="mx-auto max-w-xl py-5">
      <div className="flex justify-end px-3">
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Settings"
          onClick={onSettings}
        >
          <Settings />
        </Button>
      </div>
      {scan?.lastError && <div className="px-5 pb-5">{notice}</div>}
      <section className="px-5 pb-6" aria-label="Continue">
        <div className="text-xs font-medium text-muted-foreground">
          Continue
        </div>
        <h2 className="mt-1 font-reading text-xl leading-tight">
          {current.title}
        </h2>
        <div className="text-sm text-muted-foreground">{current.author}</div>
        <Progress className="mt-3 h-1" value={current.progress} />
        <div className="mt-4 grid grid-cols-2 gap-2">
          <Button
            variant="secondary"
            size="lg"
            onClick={() => onOpen(current.id, "read")}
          >
            <BookOpen />
            Read
          </Button>
          <Button size="lg" onClick={() => onOpen(current.id, "listen")}>
            <Headphones />
            Listen
          </Button>
        </div>
      </section>
      <ul aria-label="Library">
        {rest.map((book) => {
          const status = statusLine[book.status];
          return (
            <BookRow
              key={book.id}
              title={book.title}
              author={book.author}
              cover={
                book.cover
                  ? client.coverUrl(book.id, book.cover, "grid")
                  : undefined
              }
              onOpen={() => onOpen(book.id, "read")}
              status={
                <StatusLine dot={status.dot}>
                  {status.text}
                  {book.status === "processing" && ` ${book.sync}%`}
                  {book.match.state === "needsReview" && " · Needs review"}
                </StatusLine>
              }
            />
          );
        })}
      </ul>
    </main>
  );
}

/** Why the library is empty or may be out of date: the scan failed, or hasn't finished yet. */
function ScanNotice({ scan }: { scan?: ScanStatus }) {
  if (scan?.lastError)
    return (
      <div role="alert" className="rounded-lg border bg-muted p-3.5">
        <StatusLine
          dot="bg-destructive"
          className="font-medium text-foreground"
        >
          The server couldn't read the library folders
        </StatusLine>
        <p className="mt-1 text-sm text-muted-foreground">
          {scan.lastSuccessAt ? "Showing the library from the last scan. " : ""}
          It tries again on its own. Details: {scan.lastError}
        </p>
      </div>
    );
  return (
    <p role="status" className="text-muted-foreground">
      Scanning your library…
    </p>
  );
}
