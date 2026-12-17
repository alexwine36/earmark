import type { ReactNode } from "react";
import { BookCover } from "./book-cover";

/**
 * A library row (the List size): cover with its progress, title, series and author, a
 * status line.
 */
export function BookRow({
  title,
  series,
  author,
  cover,
  progress,
  status,
  onOpen,
}: {
  title: string;
  /** "Dune #2", under the title. */
  series?: string;
  author: string;
  /** The cover image's URL; without one, the generated cover. */
  cover?: string;
  /** Reading progress, 0–100, as the cover's bottom-edge bar; none before it's opened. */
  progress?: number;
  status: ReactNode;
  onOpen?: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        onClick={onOpen}
        disabled={!onOpen}
        className="flex w-full items-center gap-3.5 px-5 py-2.5 text-left transition-colors duration-150 hover:bg-muted disabled:hover:bg-transparent"
      >
        <BookCover
          title={title}
          author={author}
          src={cover}
          progress={progress}
          className="w-12"
        />
        <div className="min-w-0 flex-1">
          <div className="truncate font-semibold">{title}</div>
          {series && (
            <div className="truncate text-sm text-muted-foreground">
              {series}
            </div>
          )}
          <div className="truncate text-sm text-muted-foreground">{author}</div>
          <div className="mt-1">{status}</div>
        </div>
      </button>
    </li>
  );
}
