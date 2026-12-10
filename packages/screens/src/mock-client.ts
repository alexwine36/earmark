import type { DataClient, LibraryBook } from "./client";

const a = "anchored" as const;
const g = "guessed" as const;
const u = "unresolved" as const;

export const mockBooks: LibraryBook[] = [
  {
    id: "willows",
    title: "The Wind in the Willows",
    author: "Kenneth Grahame",
    chapters: [a, a, a, a, a, a, a, a, a, a, a, g],
  },
  {
    id: "middlemarch",
    title: "Middlemarch",
    author: "George Eliot",
    chapters: [a, a, a, a, g, u, u, u, u, u, u, u],
  },
  {
    id: "frankenstein",
    title: "Frankenstein",
    author: "Mary Shelley",
    chapters: [],
  },
];

export function mockClient(books: LibraryBook[] = mockBooks): DataClient {
  return { listBooks: async () => books };
}
