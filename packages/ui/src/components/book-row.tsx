import type { ReactNode } from "react";

/** A library row: cover thumbnail, title and author, and a status line (docs/ux.md). */
export function BookRow({
  title,
  author,
  cover,
  status,
  onOpen,
}: {
  title: string;
  author: string;
  /** The cover image's URL; without one, the title stands in. */
  cover?: string;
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
        {cover ? (
          <img
            src={cover}
            alt=""
            loading="lazy"
            className="aspect-[2/3] w-12 shrink-0 rounded-[3px] bg-muted object-contain"
          />
        ) : (
          <div
            aria-hidden
            className="flex aspect-[2/3] w-12 shrink-0 items-center rounded-[3px] bg-muted p-1 font-reading text-[7px] leading-tight"
          >
            {title}
          </div>
        )}
        <div className="min-w-0 flex-1">
          <div className="truncate font-semibold">{title}</div>
          <div className="truncate text-sm text-muted-foreground">{author}</div>
          <div className="mt-1">{status}</div>
        </div>
      </button>
    </li>
  );
}
