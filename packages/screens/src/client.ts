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

/** What screens need from the outside world. Web: HTTP; mobile: Tauri commands. */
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
  /** Audio file `n` of the book, in play order. */
  audioUrl(id: string, n: number): string;
  assetUrl(id: string, href: string): string;
}

async function get<T>(url: string, missing?: T): Promise<T> {
  const res = await fetch(url);
  if (res.status === 404 && missing !== undefined) return missing;
  if (!res.ok) throw new Error(`the server answered ${res.status}`);
  return res.json();
}

const book = (id: string) => `/api/books/${encodeURIComponent(id)}`;

/** The server's API, same origin (in dev, vite proxies `/api` to the server). */
export const httpClient: DataClient = {
  listBooks: () => get("/api/library"),
  health: () => get("/api/health"),
  getBook: (id) => get(book(id)),
  getContent: (id) => get(`${book(id)}/content`),
  getMap: (id) => get(`${book(id)}/map`, null),
  getPosition: (id) => get(`${book(id)}/position`),
  async savePosition(id, position) {
    // keepalive: the save on page hide must outlive the page.
    const res = await fetch(`${book(id)}/position`, {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(position),
      keepalive: true,
    });
    if (!res.ok) throw new Error(`the server answered ${res.status}`);
  },
  audioUrl: (id, n) => `${book(id)}/audio/${n}`,
  assetUrl: (id, href) =>
    `${book(id)}/assets/${href.split("/").map(encodeURIComponent).join("/")}`,
};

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
