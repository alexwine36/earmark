import type { LibraryBook, State } from "@repo/bindings";

export type { LibraryBook };

/** What screens need from the outside world. Web: HTTP; mobile: Tauri commands. */
export interface DataClient {
  listBooks(): Promise<LibraryBook[]>;
}

export function isReady(chapters: State[]): boolean {
  return chapters.length > 0 && chapters.every((s) => s !== "unresolved");
}

/** The one-line status shown on a library row. */
export function syncStatus(chapters: State[]): string {
  if (chapters.length === 0) return "Waiting for files";
  if (isReady(chapters)) return "Ready";
  const synced = chapters.filter((s) => s !== "unresolved").length;
  return `Readable · sync ${Math.round((synced / chapters.length) * 100)}%`;
}
