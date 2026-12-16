import type { ContentBlock, SearchHit } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@repo/ui/components/sheet";
import { useEffect, useMemo, useState } from "react";
import { type TocEntry, tocAt } from "./book-state";

/** How long typing pauses before the search runs. */
const DEBOUNCE_MS = 250;

/** Hits with their block's index and chapter; a hit on a block the reader lacks is dropped. */
export function placeHits(
  blocks: ContentBlock[],
  list: TocEntry[],
  hits: SearchHit[],
) {
  const index = new Map(blocks.map((b, i) => [b.id, i]));
  return hits.flatMap((hit) => {
    const i = index.get(hit.blockId);
    return i === undefined ? [] : [{ hit, i, chapter: tocAt(list, i)?.title }];
  });
}

/** What the list says, and what a screen reader hears. */
function searchWords(state: "searching" | "failed" | number | undefined) {
  if (state === undefined) return "";
  if (state === "searching") return "Searching…";
  if (state === "failed") return "Couldn't search the book. Try again.";
  if (state === 0) return "Nothing found";
  return state === 1 ? "1 match" : `${state} matches`;
}

type Found = { hits?: SearchHit[]; failed?: true };

/** The reader's search: type, see where it's found, tap one to go there. */
export function SearchSheet({
  open,
  onOpenChange,
  search,
  blocks,
  list,
  onPick,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** The book's search, stable across renders. */
  search: (q: string) => Promise<SearchHit[]>;
  blocks: ContentBlock[];
  list: TocEntry[];
  /** Go to block `i`. */
  onPick: (i: number) => void;
}) {
  const [q, setQ] = useState("");
  const [found, setFound] = useState<Found>();
  const query = q.trim();
  useEffect(() => {
    if (query.length < 2) return setFound(undefined);
    setFound({});
    let live = true;
    const t = setTimeout(
      () =>
        search(query).then(
          (hits) => live && setFound({ hits }),
          () => live && setFound({ failed: true }),
        ),
      DEBOUNCE_MS,
    );
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [query, search]);
  const placed = useMemo(
    () => placeHits(blocks, list, found?.hits ?? []),
    [blocks, list, found],
  );
  const words = searchWords(
    found === undefined
      ? undefined
      : found.failed
        ? "failed"
        : found.hits
          ? placed.length
          : "searching",
  );
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full gap-0 sm:max-w-md">
        <div className="flex flex-col gap-3 p-5 pb-3">
          <SheetTitle className="text-lg">Search the book</SheetTitle>
          <SheetDescription className="sr-only">
            Matches show as you type; pick one to read there.
          </SheetDescription>
          <Input
            type="search"
            aria-label="Search the book"
            placeholder="A word or a phrase"
            value={q}
            onChange={(e) => setQ(e.target.value)}
          />
          <p
            aria-live="polite"
            className="min-h-5 text-sm text-muted-foreground"
          >
            {words}
          </p>
        </div>
        <ol className="min-h-0 flex-1 overflow-y-auto px-2 pb-5">
          {placed.map(({ hit, i, chapter }, k) => (
            // Two hits can share a block, so the key is the hit's place in the list.
            // biome-ignore lint/suspicious/noArrayIndexKey: the list is replaced, never reordered
            <li key={k}>
              <Button
                variant="ghost"
                onClick={() => onPick(i)}
                className="h-auto w-full flex-col items-start gap-1 py-2.5 text-left font-normal whitespace-normal"
              >
                <span className="font-reading text-base leading-snug">
                  {hit.before}
                  <mark className="rounded-sm bg-primary/20 px-0.5 font-semibold text-foreground">
                    {hit.hit}
                  </mark>
                  {hit.after}
                </span>
                {chapter && (
                  <span className="text-xs text-muted-foreground">
                    {chapter}
                  </span>
                )}
              </Button>
            </li>
          ))}
        </ol>
      </SheetContent>
    </Sheet>
  );
}
