import type {
  BlockMap,
  BookDetail,
  ContentBlock,
  CoverSize,
  Health,
  LibraryBook,
  LibraryStatus,
  Position,
  Review,
} from "@repo/bindings";

export type {
  BlockMap,
  BookDetail,
  ContentBlock,
  Health,
  LibraryBook,
  Position,
  Review,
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
  /**
   * Settles a book's match (`review.seen`: the keys of `match.sources` as shown), and gives
   * the id of the book that holds its files now: a pairing keeps the lower id, so it may
   * differ. Rejects with the server's 409 when the book changed since it was shown.
   */
  review(
    id: string,
    action: "confirm" | "split" | "choose" | "pair",
    review: Review,
  ): Promise<string>;
  assetUrl(id: string, href: string): string;
  /** The book's cover at `size`; `cover` is its `LibraryBook.cover`. */
  coverUrl(id: string, cover: string, size: CoverSize): string;
}

/** The one-line status shown on a library row (ux.md), with its dot color. */
export const statusLine: Record<LibraryStatus, { text: string; dot: string }> =
  {
    // One format is a complete book, not a book missing the other (ux.md).
    ebookOnly: { text: "Ebook", dot: "bg-success" },
    audiobookOnly: { text: "Audiobook", dot: "bg-success" },
    imported: { text: "Imported", dot: "bg-success" },
    queued: { text: "Readable · queued for sync", dot: "bg-sync-guessed" },
    // The row appends the sync percentage: "Readable · sync 41%".
    processing: { text: "Readable · sync", dot: "bg-sync-guessed" },
    ready: { text: "Ready", dot: "bg-success" },
    needsAttention: { text: "Needs attention", dot: "bg-destructive" },
  };

/** The book's cover image at `size`, or none: draw the generated cover. */
export const cover = (client: DataClient, b: LibraryBook, size: CoverSize) =>
  b.cover ? client.coverUrl(b.id, b.cover, size) : undefined;
