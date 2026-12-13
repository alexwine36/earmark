import type { ContentBlock, State } from "@repo/bindings";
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
import { ArrowLeft, List, Search } from "lucide-react";
import {
  memo,
  type PointerEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { blockAtPage, bookPages, chapterTitle, charStarts } from "./book-state";

/** Where the landing wash goes after a switch; a new object restarts it. */
export type Wash = { kind: State; index: number; lo: number; hi: number };

type ReaderProps = {
  blocks: ContentBlock[];
  /** Each chapter's (spine item's) first and last block index. */
  ranges: Map<number, [number, number]>;
  assetUrl: (href: string) => string;
  layout: "paged" | "scroll";
  fontSize: number;
  /** Go to this block; pass a new object to go again. */
  target: { index: number };
  /** The reading position changed: the block at the reading line, or the target. */
  onIndex: (index: number) => void;
  /** The reader turned or scrolled the page by hand. */
  onManual: () => void;
  onPick: (index: number) => void;
  picked?: number;
  wash?: Wash | null;
  /** The block the narrator is reading during follow-along. */
  narrator?: number;
  title: string;
  onBack: () => void;
  onSettings: () => void;
  /** The Listen switch, at the end of the controls. */
  listen: ReactNode;
  /** After the page count in the controls, e.g. "9 min left in chapter". */
  left?: string;
  /** Above the bottom edge, while the controls are hidden: the landing bar, pills. */
  notice?: ReactNode;
  /** A bar over the bottom of the page (the mini player); it hides the page number. */
  bar?: ReactNode;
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
  const [pages, setPages] = useState(1);
  const [shown, setShown] = useState(false);
  const [contents, setContents] = useState(false);
  const [drag, setDrag] = useState<number>();
  const back = useRef<HTMLButtonElement>(null);
  // Opening the controls moves focus into them, so a keyboard lands on Back.
  useEffect(() => {
    if (shown) back.current?.focus();
  }, [shown]);
  // The block to keep in view across re-layouts (resize, font size).
  const anchor = useRef(target.index);
  const seen = useRef<typeof target | null>(null);
  // After a chapter turn: open the new chapter at its first or last page.
  const edge = useRef<"first" | "last" | null>(null);
  const [first, last] = ranges.get(spine) ?? [0, -1];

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

  /** Brings block `i` to the reading line (scroll) or shows its page (paged). */
  const reveal = useCallback(
    (i: number) => {
      const el = outer.current;
      const b = el?.querySelector<HTMLElement>(`[data-i="${i}"]`);
      if (!el || !b) return;
      if (layout === "scroll") {
        el.scrollTop = b.offsetTop - el.clientHeight * LINE;
        return;
      }
      const first = b.getClientRects()[0];
      const inner = el.firstElementChild?.getBoundingClientRect();
      if (!first || !inner) return;
      showPage(Math.floor((first.left - inner.left + 1) / el.clientWidth));
    },
    [layout, showPage],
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
  // biome-ignore lint/correctness/useExhaustiveDependencies: a font size change re-lays out
  useLayoutEffect(() => {
    const el = outer.current;
    if (!el || size.w === 0) return;
    const n =
      layout === "scroll"
        ? Math.ceil(el.scrollHeight / el.clientHeight)
        : Math.ceil(el.scrollWidth / el.clientWidth);
    setPages(Math.max(1, n));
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
      onIndex(i);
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
    jump,
    reveal,
    showPage,
    lineBlock,
    onIndex,
  ]);

  const settle = useCallback(() => {
    const el = outer.current;
    if (el && layout === "scroll")
      setPage(Math.floor(el.scrollTop / el.clientHeight));
    const i = lineBlock();
    if (i === undefined) return;
    anchor.current = i;
    onIndex(i);
  }, [layout, lineBlock, onIndex]);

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

  /** Goes to block `i` by hand: Contents. */
  const go = (i: number) => {
    onManual();
    jump(i);
  };

  const starts = useMemo(() => charStarts(blocks), [blocks]);
  const book = bookPages(starts, first, last, pages);
  /** Goes to book page `n` (from 0): the scrubber. */
  const toPage = (n: number) => {
    const k = n - book.before;
    if (k < 0 || k >= pages) go(blockAtPage(starts, book, n));
    else toPageHere(k);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (e.key === "Escape") return setShown(false);
      if (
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
  }, [layout, turn]);

  // Swipe to turn; a swipe isn't also a tap on a paragraph.
  const swipe = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const onPointerDown = (e: PointerEvent) => {
    swipe.current = { x: e.clientX, y: e.clientY, moved: false };
  };
  const onPointerUp = (e: PointerEvent) => {
    const s = swipe.current;
    if (!s || layout !== "paged") return;
    const dx = e.clientX - s.x;
    if (Math.abs(dx) > 40 && Math.abs(dx) > Math.abs(e.clientY - s.y)) {
      s.moved = true;
      turn(dx < 0 ? 1 : -1);
    }
  };
  /** A tap in the middle picks the paragraph under it and shows the controls. */
  const onClick = (e: React.MouseEvent) => {
    const t = e.target as HTMLElement;
    if (swipe.current?.moved || t.closest("button, a")) return;
    const b = t.closest<HTMLElement>("[data-i]");
    if (b) p.onPick(Number(b.dataset.i));
    setShown(true);
  };

  const paged = layout === "paged";
  const { wash, narrator, picked } = p;
  const maxImage = paged ? size.h * 0.9 : undefined;
  const at = drag ?? book.before + page;
  const chapter = useMemo(() => chapterTitle(blocks, first), [blocks, first]);
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      {!shown && (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => setShown(true)}
          className="sr-only focus-visible:not-sr-only focus-visible:absolute focus-visible:top-2 focus-visible:left-2 focus-visible:z-20"
        >
          Show controls
        </Button>
      )}
      <p className="truncate px-12 pt-4 pb-2 text-center text-xs text-page-muted">
        {p.title}
      </p>
      <div className="relative flex min-h-0 flex-1 flex-col">
        {/* biome-ignore lint/a11y/noStaticElementInteractions: a tap is a pointer shortcut; keyboards use "Show controls" */}
        {/* biome-ignore lint/a11y/useKeyWithClickEvents: as above; keyboard picking is deferred (design.md) */}
        <div
          ref={outer}
          onClick={onClick}
          onPointerDown={onPointerDown}
          onPointerUp={onPointerUp}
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
                  picked={i === picked}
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
              onClick={() => turn(step)}
              className={cn(
                "absolute inset-y-0 w-1/3 focus-visible:bg-page-ink/5 focus-visible:outline-none",
                side,
              )}
            />
          ))}
      </div>
      <p
        data-page-number
        className="h-10 pt-1 text-center text-xs text-page-muted tabular-nums"
      >
        {!p.bar && size.w > 0 && at + 1}
      </p>
      {/* The mini player carries its own progress. */}
      {!p.bar && (
        <Progress
          aria-label="Book progress"
          value={(100 * (at + 1)) / book.total}
          className="absolute inset-x-0 bottom-0 h-1 rounded-none"
        />
      )}
      {!shown && (p.notice || p.bar) && (
        <div className="absolute inset-x-3 bottom-3 mx-auto flex max-w-xl flex-col items-center gap-2">
          {p.notice}
          {p.bar}
        </div>
      )}

      {shown && (
        <>
          <div
            aria-hidden
            onClick={() => setShown(false)}
            className="absolute inset-0 z-10 bg-black/40"
          />
          <header className="absolute inset-x-0 top-0 z-10 flex h-14 items-center gap-1 bg-page px-2 shadow-sm">
            <Button
              ref={back}
              variant="ghost"
              size="icon-lg"
              aria-label="Back"
              onClick={p.onBack}
            >
              <ArrowLeft className="size-5" />
            </Button>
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
            <Button
              variant="ghost"
              size="icon-lg"
              aria-label="Reading settings"
              onClick={p.onSettings}
              className="font-reading text-lg"
            >
              Aa
            </Button>
          </header>
          <div className="absolute inset-x-3 bottom-3 z-10 mx-auto flex max-w-xl flex-col gap-3 rounded-2xl bg-page p-4 shadow-pill">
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
            <div className="flex items-center justify-between gap-3">
              {/* shortcut: search doesn't exist yet; wire it up when it does. */}
              <Button
                variant="ghost"
                size="icon-lg"
                aria-label="Search"
                disabled
              >
                <Search className="size-5" />
              </Button>
              {p.listen}
            </div>
          </div>
        </>
      )}

      <Sheet open={contents} onOpenChange={setContents}>
        <SheetContent side="left" className="w-80 overflow-y-auto p-5">
          <SheetTitle className="text-lg">Contents</SheetTitle>
          <SheetDescription className="sr-only">
            The book's chapters.
          </SheetDescription>
          <ol>
            {[...ranges].map(([s, [f]], k) => (
              <li key={s}>
                <Button
                  variant="ghost"
                  aria-current={s === spine ? "true" : undefined}
                  onClick={() => {
                    setContents(false);
                    setShown(false);
                    go(f);
                  }}
                  className="h-auto w-full justify-start py-2.5 text-left whitespace-normal aria-[current]:font-semibold"
                >
                  {chapterTitle(blocks, f) ?? `Part ${k + 1}`}
                </Button>
              </li>
            ))}
          </ol>
        </SheetContent>
      </Sheet>
    </div>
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
  if (b.kind === "heading")
    return (
      <h2
        {...attrs}
        className="mt-[1.5em] mb-[1em] text-center text-[1.3em] leading-tight font-medium text-balance break-after-avoid"
      >
        {b.text}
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
      {b.text}
    </p>
  );
});
