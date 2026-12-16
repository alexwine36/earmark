import type { ContentBlock, SearchHit, State } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { Progress } from "@repo/ui/components/progress";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@repo/ui/components/sheet";
import { Slider } from "@repo/ui/components/slider";
import { cn } from "@repo/ui/lib/utils";
import { ArrowDown, ArrowLeft, List, Play, Search } from "lucide-react";
import {
  memo,
  type PointerEvent,
  type ReactNode,
  type Ref,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  blockAtPage,
  bookPages,
  charStarts,
  charsPerPage,
  PAGE_CHARS,
  pageAt,
  toc,
  tocAt,
} from "./book-state";
import { SearchSheet } from "./search";

/** Where the landing wash goes after a switch; a new object restarts it. */
export type Wash = { kind: State; index: number; lo: number; hi: number };

type ReaderProps = {
  blocks: ContentBlock[];
  /** The narrated book's last block (`narratedEnd`), reported once it's on screen. */
  end: number;
  /** Each chapter's (spine item's) first and last block index. */
  ranges: Map<number, [number, number]>;
  assetUrl: (href: string) => string;
  layout: "paged" | "scroll";
  fontSize: number;
  /** Go to this block; pass a new object to go again. */
  target: { index: number };
  /** The reading position changed: the block at the reading line, or the target. */
  onIndex: (index: number) => void;
  /** The block at the reading line, as last reported: names the chapter in the header. */
  index: number;
  /** The reader turned or scrolled the page by hand. */
  onManual: () => void;
  wash?: Wash | null;
  /** The block the narrator is reading during follow-along. */
  narrator?: number;
  title: string;
  onBack: () => void;
  onSettings: () => void;
  /** The bookmark control, in the top bar. */
  bookmark: ReactNode;
  /** The Listen switch, at the end of the controls. */
  listen: ReactNode;
  /** After the page count in the controls, e.g. "9 min left in chapter". */
  left?: string;
  /** A row under the page: the landing bar, pills. */
  notice?: ReactNode;
  /** A row at the bottom (the mini player), in place of the page number and progress. */
  bar?: ReactNode;
  /**
   * Follow-along: what "Play from here" on block `i` does, or null where it can't play
   * (nothing before it is synced). A tapped paragraph that can play offers it.
   */
  playFrom?: (i: number) => (() => void) | null;
  /** Set once the reader pages away from the narrator: "Back to the narrator · p. N". */
  onBackToNarrator?: () => void;
  /** The book's search, stable across renders. */
  search: (q: string) => Promise<SearchHit[]>;
  /** A search result was picked: go to block `i` and mark it. */
  onFound: (i: number) => void;
};

/** The reading line sits about 30% down the page, where the eye rests (ux.md). */
const LINE = 0.3;
/** Space between pages, which is also the page's side margin (2 × 24 px). */
const GAP = 48;

/** Taps on the outer thirds turn the page; the middle third shows the controls. */
const HIT_ZONES = [
  [-1, "Previous page", "left-0"],
  [1, "Next page", "right-0"],
] as const;

/**
 * Renders one chapter (spine item) at a time. Paged: CSS columns one page wide, turned by
 * scrolling the clipped container a page at a time. Scroll: a plain scrolling column.
 * Text first: the controls show on a tap in the middle (docs/ux.md, "Design push decisions").
 */
export function Reader(p: ReaderProps) {
  const { blocks, ranges, target, layout, onIndex, onManual } = p;
  const outer = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [spine, setSpine] = useState(blocks[target.index]?.spine ?? 0);
  const [page, setPage] = useState(0);
  // Each chapter laid out at this page size and font: spine → [characters, pages].
  const [laid, setLaid] = useState({
    key: "",
    pages: new Map<number, [number, number]>(),
  });
  const pages = laid.pages.get(spine)?.[1] ?? 1;
  const [shown, setShown] = useState(false);
  const [contents, setContents] = useState(false);
  const [searching, setSearching] = useState(false);
  const [drag, setDrag] = useState<number>();
  // The picked paragraph and the page it was picked on: any page turn clears it.
  const [picked, setPicked] = useState<{ i: number; on: string }>();
  const here = `${spine}/${page}`;
  const play = picked?.on === here ? p.playFrom?.(picked.i) : undefined;
  const pick = play ? picked?.i : undefined;
  const back = useRef<HTMLButtonElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const showButton = useRef<HTMLButtonElement>(null);
  const refocus = useRef(false);
  const byKey = useRef(false);
  // Opening the controls by keyboard moves focus to Back, ring and all; a tap focuses the
  // dialog, with no ring. Closing them by keyboard goes back to "Show controls".
  useEffect(() => {
    if (shown) (byKey.current ? back : dialog).current?.focus();
    else if (refocus.current) showButton.current?.focus();
    refocus.current = false;
    byKey.current = false;
  }, [shown]);
  // The block to keep in view across re-layouts (resize, font size).
  const anchor = useRef(target.index);
  const seen = useRef<typeof target | null>(null);
  // After a chapter turn: open the new chapter at its first or last page.
  const edge = useRef<"first" | "last" | null>(null);
  const [first, last] = ranges.get(spine) ?? [0, -1];
  const starts = useMemo(() => charStarts(blocks), [blocks]);

  useLayoutEffect(() => {
    const el = outer.current;
    if (!el) return;
    const ro = new ResizeObserver(() =>
      setSize({ w: el.clientWidth, h: el.clientHeight }),
    );
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  /** The block at the reading line on the visible page, if a block is there. */
  const lineBlock = useCallback(() => {
    const el = outer.current;
    if (!el) return undefined;
    const o = el.getBoundingClientRect();
    // Between blocks, or on a short last page, look higher, up to the top.
    for (let y = o.height * LINE; y > 0; y -= 16) {
      const hit = document
        .elementFromPoint(o.left + o.width / 2, o.top + y)
        ?.closest<HTMLElement>("[data-i]");
      if (hit && el.contains(hit)) return Number(hit.dataset.i);
    }
    return undefined;
  }, []);

  /**
   * The position to report for block `i` at the reading line: the narrated book's last
   * block once its end is on screen, so reaching it finishes the book, else the book's
   * last block once that's on screen, so its progress is full.
   */
  const reported = useCallback(
    (i: number) => {
      const el = outer.current;
      if (!el) return i;
      const o = el.getBoundingClientRect();
      const shown = (at: number) => {
        const rects = el.querySelector(`[data-i="${at}"]`)?.getClientRects();
        const box = rects?.[rects.length - 1];
        return (
          !!box &&
          box.left >= o.left - 1 &&
          box.right <= o.right + 1 &&
          box.bottom <= o.bottom + 1
        );
      };
      return [p.end, blocks.length - 1].find((at) => at >= i && shown(at)) ?? i;
    },
    [blocks, p.end],
  );

  const showPage = useCallback(
    (n: number) => {
      const el = outer.current;
      if (!el) return;
      if (layout === "scroll") el.scrollTop = n * el.clientHeight;
      else el.scrollLeft = n * el.clientWidth;
      setPage(n);
    },
    [layout],
  );

  /** The page of this chapter that `reveal(i)` goes to, from the layout; none off it. */
  const pageOf = useCallback(
    (i: number) => {
      const el = outer.current;
      const b = el?.querySelector<HTMLElement>(`[data-i="${i}"]`);
      if (!el || !b) return undefined;
      if (layout === "scroll")
        return Math.max(0, Math.floor(b.offsetTop / el.clientHeight - LINE));
      const first = b.getClientRects()[0];
      const inner = el.firstElementChild?.getBoundingClientRect();
      if (!first || !inner) return undefined;
      return Math.floor((first.left - inner.left + 1) / el.clientWidth);
    },
    [layout],
  );

  /** Brings block `i` to the reading line (scroll) or shows its page (paged). */
  const reveal = useCallback(
    (i: number) => {
      const el = outer.current;
      const b = el?.querySelector<HTMLElement>(`[data-i="${i}"]`);
      if (!el || !b) return;
      if (layout === "scroll")
        el.scrollTop = b.offsetTop - el.clientHeight * LINE;
      else {
        const k = pageOf(i);
        if (k !== undefined) showPage(k);
      }
    },
    [layout, showPage, pageOf],
  );

  /** Goes to block `i`, in this chapter or the one holding it. */
  const jump = useCallback(
    (i: number) => {
      anchor.current = i;
      onIndex(i);
      const s = blocks[i]?.spine;
      if (s !== undefined && s !== spine) setSpine(s);
      else reveal(i);
    },
    [blocks, spine, onIndex, reveal],
  );

  // Lay out, then go where we should be: a new target, a chapter edge, or the anchor.
  useLayoutEffect(() => {
    const el = outer.current;
    if (!el || size.w === 0 || size.h === 0) return;
    const n = Math.max(
      1,
      layout === "scroll"
        ? Math.ceil(el.scrollHeight / el.clientHeight)
        : Math.ceil(el.scrollWidth / el.clientWidth),
    );
    const key = `${size.w}x${size.h}/${p.fontSize}/${layout}`;
    const chars = (starts[last + 1] ?? 0) - (starts[first] ?? 0);
    setLaid((l) => {
      const known = l.key === key ? l.pages : new Map();
      if (known.get(spine)?.[1] === n) return l;
      return { key, pages: new Map(known).set(spine, [chars, n]) };
    });
    if (seen.current !== target) {
      seen.current = target;
      jump(target.index);
      return;
    }
    if (edge.current) {
      if (layout === "scroll") el.scrollTop = 0;
      else showPage(edge.current === "first" ? 0 : Math.max(0, n - 1));
      edge.current = null;
      const i = lineBlock() ?? first;
      anchor.current = i;
      onIndex(reported(i));
      return;
    }
    reveal(anchor.current);
  }, [
    target,
    spine,
    size,
    p.fontSize,
    layout,
    first,
    last,
    starts,
    jump,
    reveal,
    showPage,
    lineBlock,
    onIndex,
    reported,
  ]);

  const settle = useCallback(() => {
    const el = outer.current;
    if (el && layout === "scroll")
      setPage(Math.floor(el.scrollTop / Math.max(1, el.clientHeight)));
    const i = lineBlock();
    if (i === undefined) return;
    anchor.current = i;
    onIndex(reported(i));
  }, [layout, lineBlock, onIndex, reported]);

  // Scrolling settles once a frame at most.
  const frame = useRef(0);
  const onScroll = useCallback(() => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(settle);
  }, [settle]);
  useEffect(() => () => cancelAnimationFrame(frame.current), []);

  const toChapter = useCallback(
    (step: 1 | -1) => {
      const keys = [...ranges.keys()];
      const next = keys[keys.indexOf(spine) + step];
      if (next === undefined) return;
      edge.current = step > 0 ? "first" : "last";
      setSpine(next);
      onManual();
    },
    [ranges, spine, onManual],
  );

  /** Page `k` of this chapter, by hand. */
  const toPageHere = useCallback(
    (k: number) => {
      showPage(k);
      onManual();
      settle();
    },
    [showPage, onManual, settle],
  );

  const turn = useCallback(
    (step: 1 | -1) => {
      const next = page + step;
      if (next < 0 || next >= pages) return toChapter(step);
      toPageHere(next);
    },
    [page, pages, toChapter, toPageHere],
  );

  /**
   * Tabbing to a contents entry on another page scrolls the clipped pages part-way to it:
   * turn to its whole page instead.
   */
  const onFocus = (e: React.FocusEvent) => {
    const hit = (e.target as HTMLElement).closest<HTMLElement>("[data-i]");
    const k = hit ? pageOf(Number(hit.dataset.i)) : undefined;
    if (k !== undefined) toPageHere(k);
  };

  /** Goes to block `i` by hand: Contents. */
  const go = (i: number) => {
    onManual();
    jump(i);
  };

  // A page of text at this size and font, until a full chapter is measured.
  const guess =
    size.w > GAP && size.h > 0
      ? ((size.w - GAP) / (0.5 * p.fontSize)) * (size.h / (1.6 * p.fontSize))
      : PAGE_CHARS;
  const book = bookPages(
    starts,
    first,
    last,
    pages,
    charsPerPage(laid.pages.values(), guess),
  );
  /** Goes to book page `n` (from 0): the scrubber. */
  const toPage = (n: number) => {
    const k = n - book.before;
    if (k < 0 || k >= pages) go(blockAtPage(starts, book, n));
    else toPageHere(k);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (
        shown ||
        e.defaultPrevented ||
        t.closest("input, [role=slider], [role=dialog]") ||
        // Space on a focused control presses it.
        (e.key === " " && t.closest("button, a, [role=button]"))
      )
        return;
      if (layout !== "paged") return;
      if (["ArrowRight", "PageDown", " "].includes(e.key)) turn(1);
      else if (["ArrowLeft", "PageUp"].includes(e.key)) turn(-1);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [layout, turn, shown]);

  // Swipe to turn, anywhere on the page; the click that ends a swipe isn't also a tap.
  const swipe = useRef<{ x: number; y: number } | null>(null);
  const swiped = useRef(false);
  const onPointerDown = (e: PointerEvent) => {
    swipe.current = { x: e.clientX, y: e.clientY };
    // A touch that moved gets no click, so the flag is cleared here, not only by one.
    swiped.current = false;
  };
  const onPointerUp = (e: PointerEvent) => {
    const s = swipe.current;
    swipe.current = null;
    // A mouse drag selects text; only touch and pen swipe.
    if (!s || layout !== "paged" || e.pointerType === "mouse") return;
    const dx = e.clientX - s.x;
    if (Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(e.clientY - s.y)) {
      swiped.current = true;
      turn(dx < 0 ? 1 : -1);
    }
  };
  /** Whether this click ends a swipe; it's read once. */
  const endsSwipe = () => {
    const s = swiped.current;
    swiped.current = false;
    return s;
  };
  /**
   * A tap in the middle shows the controls (not on a button, a link or a selection). While
   * following along, a tap on a paragraph picks it instead; a second tap on it shows them.
   * A tap on a contents entry goes where it links.
   */
  const onClick = (e: React.MouseEvent) => {
    const t = e.target as HTMLElement;
    const link = t.closest<HTMLElement>("[data-link]")?.dataset.link;
    const to = link ? blocks.findIndex((b) => b.id === link) : -1;
    if (to >= 0 && !endsSwipe()) return go(to);
    if (t.closest("button, a")) return;
    if (endsSwipe() || getSelection()?.isCollapsed === false) return;
    const hit = t.closest<HTMLElement>("[data-i]");
    const i = hit ? Number(hit.dataset.i) : undefined;
    const pickIt = i !== undefined && i !== pick && !!p.playFrom?.(i);
    setPicked(pickIt ? { i, on: here } : undefined);
    if (!pickIt) setShown(true);
  };
  const hide = () => {
    refocus.current = true;
    setShown(false);
  };

  const paged = layout === "paged";
  const { wash, narrator } = p;
  const maxImage = paged ? size.h * 0.9 : undefined;
  const at = drag ?? book.before + page;
  const contentsList = useMemo(() => toc(blocks), [blocks]);
  // By the reading line: a chapter can start partway through a file.
  const contentsHere = tocAt(contentsList, p.index);
  const chapter = contentsHere?.title;
  // The narrator's page, where "Back to the narrator" goes: measured in this chapter.
  const backPage =
    p.onBackToNarrator && narrator !== undefined
      ? narrator >= first && narrator <= last
        ? book.before + (pageOf(narrator) ?? 0)
        : pageAt(starts, book, narrator)
      : undefined;
  const notice = (backPage !== undefined || play || p.notice) && (
    <>
      {p.notice}
      {backPage !== undefined && (
        <Pill onClick={() => p.onBackToNarrator?.()}>
          Back to the narrator · p. {backPage + 1}
          <ArrowDown className="size-4" />
        </Pill>
      )}
      {play && (
        <Pill
          label={`Play from here: ${opening(blocks[pick ?? 0]?.text ?? "")}`}
          onClick={() => {
            play();
            setPicked(undefined);
          }}
        >
          <Play className="size-4 fill-current" />
          Play from here
        </Pill>
      )}
    </>
  );
  // Under the page; above the controls' panel while they're open.
  const pageNotice = !shown && notice;
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      {!shown && (
        <Button
          ref={showButton}
          variant="ghost"
          size="sm"
          onClick={() => {
            byKey.current = true;
            setShown(true);
          }}
          className="sr-only focus-visible:not-sr-only focus-visible:absolute focus-visible:top-2 focus-visible:left-2 focus-visible:z-20"
        >
          Show controls
        </Button>
      )}
      <p className="truncate px-12 pt-4 pb-2 text-center text-xs text-page-muted">
        {p.title}
      </p>
      {/* biome-ignore lint/a11y/noStaticElementInteractions: taps and swipes are pointer shortcuts; keyboards use "Show controls" and the page buttons */}
      {/* biome-ignore lint/a11y/useKeyWithClickEvents: as above */}
      <div
        inert={shown}
        onClick={onClick}
        onPointerDown={onPointerDown}
        onPointerUp={onPointerUp}
        className="relative flex min-h-0 flex-1 flex-col"
      >
        <div
          ref={outer}
          onScroll={paged ? undefined : onScroll}
          onWheel={paged ? undefined : onManual}
          onTouchMove={paged ? undefined : onManual}
          className={cn(
            "mx-auto min-h-0 w-full max-w-[calc(34em+48px)] flex-1",
            paged ? "overflow-hidden" : "overflow-y-auto overscroll-contain",
          )}
          style={{ fontSize: p.fontSize }}
        >
          <article
            aria-label="Book text"
            onFocus={paged ? onFocus : undefined}
            className="hyphens-auto text-justify font-reading leading-[1.6] text-pretty [&_h2+p]:indent-0 [&>p:first-child]:indent-0"
            style={
              paged
                ? {
                    height: "100%",
                    columnWidth: Math.max(1, size.w - GAP),
                    columnGap: GAP,
                    columnFill: "auto",
                    padding: `0 ${GAP / 2}px`,
                  }
                : { padding: `24px ${GAP / 2}px 40vh` }
            }
          >
            {!paged && first > 0 && (
              <ChapterButton onClick={() => toChapter(-1)}>
                ‹ Previous chapter
              </ChapterButton>
            )}
            {blocks.slice(first, last + 1).map((b, k) => {
              const i = first + k;
              const land = wash && i >= wash.lo && i <= wash.hi ? wash : null;
              // A new landing remounts the block, which restarts the wash.
              const key = land ? `${b.id}:${land.index}` : b.id;
              return (
                <Block
                  key={key}
                  block={b}
                  index={i}
                  assetUrl={p.assetUrl}
                  land={land?.kind}
                  mark={i === wash?.index || i === narrator}
                  narrator={i === narrator}
                  picked={i === pick}
                  maxImage={maxImage}
                />
              );
            })}
            {!paged && last < blocks.length - 1 && (
              <ChapterButton onClick={() => toChapter(1)}>
                Next chapter ›
              </ChapterButton>
            )}
          </article>
        </div>
        {paged &&
          HIT_ZONES.map(([step, label, side]) => (
            <button
              key={label}
              type="button"
              aria-label={label}
              onClick={() => endsSwipe() || turn(step)}
              // Not focused by a click, so its focus tint never stays behind after a turn.
              onMouseDown={(e) => e.preventDefault()}
              className={cn(
                "absolute inset-y-0 w-1/3 focus-visible:bg-page-ink/5 focus-visible:outline-none",
                side,
              )}
            />
          ))}
      </div>
      {/* A notice never changes the page's height, which would re-lay it out: with the
          mini player up it has a row of its own, kept while the player is; without, it
          floats over the bottom of the page for its few seconds. */}
      <div inert={shown} className="relative">
        {p.bar ? (
          // The mini player carries its own progress.
          <div className="mx-auto w-full max-w-xl px-3 pb-3">
            {/* Tall enough for two pills: Back to the narrator and Play from here. */}
            <div className="flex h-22 flex-col items-center justify-end gap-2 pb-2">
              {pageNotice}
            </div>
            <p aria-live="polite" className="sr-only">
              {pick !== undefined &&
                `Picked the paragraph “${opening(blocks[pick]?.text ?? "")}”`}
            </p>
            {p.bar}
          </div>
        ) : (
          <>
            {pageNotice && (
              // Above the contents entries, which sit above the page's tap zones.
              <div className="absolute inset-x-3 bottom-full z-20 mx-auto flex max-w-xl flex-col items-center gap-2">
                {notice}
              </div>
            )}
            <p
              data-page-number
              className="h-10 pt-1 text-center text-xs text-page-muted tabular-nums"
            >
              {size.w > 0 && at + 1}
            </p>
            <Progress
              aria-label="Book progress"
              value={(100 * (at + 1)) / book.total}
              className="absolute inset-x-0 bottom-0 h-1 rounded-none"
            />
          </>
        )}
      </div>

      {shown && (
        <>
          <div
            aria-hidden
            onClick={() => setShown(false)}
            className="absolute inset-0 z-10 bg-black/40"
          />
          <div
            ref={dialog}
            role="dialog"
            aria-label="Reading controls"
            // A click on a blank part of the panel keeps focus here, so Escape still works.
            tabIndex={-1}
            className="outline-none"
            onKeyDown={(e) => e.key === "Escape" && hide()}
          >
            <TopBar
              backRef={back}
              onBack={p.onBack}
              onSettings={p.onSettings}
              className="absolute inset-x-0 top-0 z-10 bg-page shadow-sm"
            >
              <h1 className="min-w-0 flex-1 truncate text-center text-sm font-semibold">
                {chapter ?? p.title}
              </h1>
              <Button
                variant="ghost"
                size="icon-lg"
                aria-label="Contents"
                onClick={() => setContents(true)}
              >
                <List className="size-5" />
              </Button>
              {p.bookmark}
            </TopBar>
            <div className="absolute inset-x-3 bottom-3 z-10 mx-auto flex max-w-xl flex-col gap-3 rounded-2xl bg-page p-4 shadow-pill">
              {/* The notice row moves above the panel while it's open, so a tap on a
                  disabled Listen can say why right there. */}
              {notice && (
                <div className="absolute inset-x-0 bottom-full mb-3 flex flex-col items-center gap-2">
                  {notice}
                </div>
              )}
              <Slider
                aria-label="Page"
                aria-valuetext={`Page ${at + 1} of ${book.total}`}
                value={[at]}
                max={Math.max(0, book.total - 1)}
                onValueChange={([n]) => setDrag(n)}
                onValueCommit={([n]) => {
                  setDrag(undefined);
                  if (n !== undefined) toPage(n);
                }}
              />
              <p className="text-center text-xs text-page-muted tabular-nums">
                p. {at + 1} of {book.total}
                {p.left && ` · ${p.left}`}
              </p>
              <div className="flex items-center justify-between">
                <Button
                  variant="ghost"
                  size="icon-lg"
                  aria-label="Search the book"
                  onClick={() => setSearching(true)}
                >
                  <Search className="size-5" />
                </Button>
                {p.listen}
              </div>
            </div>
          </div>
        </>
      )}

      <SearchSheet
        open={searching}
        onOpenChange={setSearching}
        search={p.search}
        blocks={blocks}
        list={contentsList}
        onPick={(i) => {
          setSearching(false);
          setShown(false);
          p.onFound(i);
        }}
      />
      <Sheet open={contents} onOpenChange={setContents}>
        <SheetContent side="left" className="w-80 overflow-y-auto p-5">
          <SheetTitle className="text-lg">Contents</SheetTitle>
          <SheetDescription className="sr-only">
            The book's chapters.
          </SheetDescription>
          <ol>
            {contentsList.map((c) => (
              <li key={c.first} className={cn(c.nested && "pl-5")}>
                <Button
                  variant="ghost"
                  aria-current={c === contentsHere ? "true" : undefined}
                  onClick={() => {
                    setContents(false);
                    setShown(false);
                    go(c.first);
                  }}
                  className="h-auto w-full justify-start py-2.5 text-left whitespace-normal aria-[current]:font-semibold"
                >
                  {c.title}
                </Button>
              </li>
            ))}
          </ol>
        </SheetContent>
      </Sheet>
    </div>
  );
}

/** The reader's top bar: Back, then `children`, then Aa. */
function TopBar({
  backRef,
  onBack,
  onSettings,
  className,
  children,
}: {
  backRef?: Ref<HTMLButtonElement>;
  onBack: () => void;
  onSettings: () => void;
  className?: string;
  children: ReactNode;
}) {
  return (
    <header className={cn("flex h-14 items-center gap-1 px-2", className)}>
      <Button
        ref={backRef}
        variant="ghost"
        size="icon-lg"
        aria-label="Back to the book"
        onClick={onBack}
      >
        <ArrowLeft className="size-5" />
      </Button>
      {children}
      <SettingsButton onClick={onSettings} />
    </header>
  );
}

/** Aa: the reading settings, in the reader's top bar and the player's. */
export function SettingsButton({ onClick }: { onClick: () => void }) {
  return (
    <Button
      variant="ghost"
      size="icon-lg"
      aria-label="Reading settings"
      onClick={onClick}
      className="font-reading text-lg"
    >
      Aa
    </Button>
  );
}

/** A paragraph's first few words, to name it. */
const opening = (text: string) => `${text.split(/\s+/).slice(0, 6).join(" ")}…`;

function Pill({
  onClick,
  label,
  children,
}: {
  onClick: () => void;
  label?: string;
  children: ReactNode;
}) {
  return (
    <Button
      variant="pill"
      size="sm"
      aria-label={label}
      onClick={onClick}
      className="h-9 bg-page-ink px-3.5 text-page hover:bg-page-ink"
    >
      {children}
    </Button>
  );
}

function ChapterButton({
  onClick,
  children,
}: {
  onClick: () => void;
  children: string;
}) {
  return (
    <div className="my-8 text-center font-sans">
      <Button variant="ghost" onClick={onClick}>
        {children}
      </Button>
    </div>
  );
}

const Block = memo(function Block({
  block: b,
  index,
  assetUrl,
  land,
  mark,
  narrator,
  picked,
  maxImage,
}: {
  block: ContentBlock;
  index: number;
  assetUrl: (href: string) => string;
  land?: State;
  mark: boolean;
  narrator: boolean;
  picked: boolean;
  maxImage?: number;
}) {
  const attrs = {
    "data-i": index,
    "data-block": "",
    "data-land": land,
    "data-mark": mark ? "" : undefined,
    "data-narrator": narrator ? "" : undefined,
    "data-picked": picked ? "" : undefined,
  };
  // A contents entry: raised over the page-turn zones, so a tap on it is never a turn.
  const text = b.link ? (
    <button
      type="button"
      data-link={b.link}
      className="relative z-10 cursor-pointer text-start underline decoration-current/30 underline-offset-[0.2em] hover:decoration-current"
    >
      {b.text}
    </button>
  ) : (
    b.text
  );
  if (b.kind === "heading")
    return (
      <h2
        {...attrs}
        className="mt-[1.5em] mb-[1em] text-center text-[1.3em] leading-tight font-medium text-balance break-after-avoid"
      >
        {text}
      </h2>
    );
  if (b.kind === "image")
    return b.href ? (
      <figure {...attrs} className="my-[1em] break-inside-avoid">
        <img
          src={assetUrl(b.href)}
          alt={b.text}
          loading="lazy"
          className="mx-auto max-w-full"
          style={{ maxHeight: maxImage }}
        />
      </figure>
    ) : null;
  return (
    <p {...attrs} className="indent-[1.4em]">
      {text}
    </p>
  );
});
