import type {
  BlockMap,
  BookDetail,
  ContentBlock,
  Health,
  LibraryBook,
  LibraryStatus,
  Position,
} from "@repo/bindings";

export type {
  BlockMap,
  BookDetail,
  ContentBlock,
  Health,
  LibraryBook,
  Position,
};

/**
 * What screens need from the outside world. Web: HTTP (apps/web); mobile: Tauri commands.
 * Audio goes through the `Player` the screen is given instead.
 */
export interface DataClient {
  listBooks(): Promise<LibraryBook[]>;
  health(): Promise<Health>;
  getBook(id: string): Promise<BookDetail>;
  getContent(id: string): Promise<ContentBlock[]>;
  /** `null` until processing has produced a first map. */
  getMap(id: string): Promise<BlockMap | null>;
  /** `null` before the book is first opened. */
  getPosition(id: string): Promise<Position | null>;
  savePosition(id: string, position: Position): Promise<void>;
  assetUrl(id: string, href: string): string;
}

/** The one-line status shown on a library row (ux.md), with its dot color. */
export const statusLine: Record<LibraryStatus, { text: string; dot: string }> =
  {
    wanted: { text: "Wanted", dot: "bg-muted-foreground" },
    ebookMissing: { text: "Waiting for the ebook", dot: "bg-sync-guessed" },
    audiobookMissing: {
      text: "Waiting for the audiobook",
      dot: "bg-sync-guessed",
    },
    imported: { text: "Imported", dot: "bg-success" },
    queued: { text: "Readable · queued for sync", dot: "bg-sync-guessed" },
    // The row appends the sync percentage: "Readable · sync 41%".
    processing: { text: "Readable · sync", dot: "bg-sync-guessed" },
    ready: { text: "Ready", dot: "bg-success" },
    needsAttention: { text: "Needs attention", dot: "bg-destructive" },
  };
