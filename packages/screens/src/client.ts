import type { State } from "@repo/bindings";

export type LibraryBook = {
  id: string;
  title: string;
  author: string;
  /** Sync state per chapter, in reading order. Empty until processing starts. */
  chapters: State[];
};

/** What screens need from the outside world. Web: HTTP; mobile: Tauri commands. */
export interface DataClient {
  listBooks(): Promise<LibraryBook[]>;
}

/** The one-line status shown on a library row. */
export function syncStatus(chapters: State[]): string {
  if (chapters.length === 0) return "Waiting for files";
  const synced = chapters.filter((s) => s !== "unresolved").length;
  if (synced === chapters.length) return "Ready";
  return `Readable · sync ${Math.round((synced / chapters.length) * 100)}%`;
}
