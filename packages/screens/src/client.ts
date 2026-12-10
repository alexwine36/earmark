import type { LibraryBook, LibraryStatus } from "@repo/bindings";

export type { LibraryBook };

/** What screens need from the outside world. Web: HTTP; mobile: Tauri commands. */
export interface DataClient {
  listBooks(): Promise<LibraryBook[]>;
}

/** The server's API, same origin (in dev, vite proxies `/api` to the server). */
export const httpClient: DataClient = {
  async listBooks() {
    const res = await fetch("/api/library");
    if (!res.ok) throw new Error(`the server answered ${res.status}`);
    return res.json();
  },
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
