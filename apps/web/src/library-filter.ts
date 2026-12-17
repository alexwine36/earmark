import type { Filter } from "@repo/screens/library-state";

/** The library's filter when it was last open, so a book's Back returns to it. */
export const lastLibrary: { filter?: Filter } = {};
