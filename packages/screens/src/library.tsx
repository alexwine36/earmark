import { Button } from "@repo/ui/components/button";
import { Progress } from "@repo/ui/components/progress";
import { cn } from "@repo/ui/lib/utils";
import { BookOpen, Headphones } from "lucide-react";
import { useEffect, useState } from "react";
import {
  type DataClient,
  isReady,
  type LibraryBook,
  syncStatus,
} from "./client";

export function LibraryScreen({ client }: { client: DataClient }) {
  const [books, setBooks] = useState<LibraryBook[]>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    let live = true;
    client.listBooks().then(
      (b) => live && setBooks(b),
      (e: unknown) => live && setError(String(e)),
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
  const [current, ...rest] = books;
  if (!current) return <p className="p-5">Your library is empty.</p>;

  return (
    <main className="mx-auto max-w-xl py-5">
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
          <Button variant="secondary" size="lg">
            <BookOpen />
            Read
          </Button>
          <Button size="lg">
            <Headphones />
            Listen
          </Button>
        </div>
      </section>
      <ul aria-label="Library">
        {rest.map((book) => (
          <BookRow key={book.id} book={book} />
        ))}
      </ul>
    </main>
  );
}

function BookRow({ book }: { book: LibraryBook }) {
  const status = syncStatus(book.chapters);
  return (
    <li className="flex items-center gap-3.5 px-5 py-2.5">
      <div className="flex aspect-[2/3] w-12 items-center rounded-[3px] bg-muted p-1 font-reading text-[7px] leading-tight">
        {book.title}
      </div>
      <div className="min-w-0 flex-1">
        <div className="truncate font-semibold">{book.title}</div>
        <div className="truncate text-sm text-muted-foreground">
          {book.author}
        </div>
        <div className="mt-1 flex items-center gap-2 text-[13px] text-muted-foreground">
          <span
            className={cn(
              "size-[7px] rounded-full",
              isReady(book.chapters) ? "bg-success" : "bg-sync-guessed",
            )}
          />
          {status}
        </div>
      </div>
    </li>
  );
}
