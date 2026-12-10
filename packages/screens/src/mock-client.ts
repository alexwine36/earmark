import type { DataClient, LibraryBook } from "./client";

const a = "anchored" as const;
const g = "guessed" as const;
const u = "unresolved" as const;

const mockBooks: LibraryBook[] = [
  {
    id: "willows",
    title: "The Wind in the Willows",
    author: "Kenneth Grahame",
    progress: 6,
    status: "ready",
    sync: 98,
    chapters: [a, a, a, a, a, a, a, a, a, a, a, g],
  },
  {
    id: "middlemarch",
    title: "Middlemarch",
    author: "George Eliot",
    progress: 0,
    status: "processing",
    sync: 41,
    chapters: [a, a, a, a, g, u, u, u, u, u, u, u],
  },
  {
    id: "frankenstein",
    title: "Frankenstein",
    author: "Mary Shelley",
    progress: 0,
    status: "audiobookMissing",
    sync: 0,
    chapters: [],
  },
  {
    id: "dracula",
    title: "Dracula",
    author: "Bram Stoker",
    progress: 0,
    status: "wanted",
    sync: 0,
    chapters: [],
  },
];

export function mockClient(books: LibraryBook[] = mockBooks): DataClient {
  return { listBooks: async () => books };
}
