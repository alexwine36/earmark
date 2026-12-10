import type { ContentBlock, State } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { cn } from "@repo/ui/lib/utils";
import {
  memo,
  type PointerEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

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
};

/** The reading line sits about 30% down the page, where the eye rests (ux.md). */
const LINE = 0.3;
/** Space between pages, which is also the page's side margin (2 × 24 px). */
const GAP = 48;

const HIT_ZONES = [
  [-1, "Previous page", "left-0"],
  [1, "Next page", "right-0"],
] as const;

/**
 * Renders one chapter (spine item) at a time. Paged: CSS columns one page wide, turned by
 * scrolling the clipped container a page at a time. Scroll: a plain scrolling column.
 */
export const Reader = memo(function Reader(p: ReaderProps) {
  const { blocks, ranges, target, layout, onIndex, onManual } = p;
  const outer = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [spine, setSpine] = useState(blocks[target.index]?.spine ?? 0);
  const [page, setPage] = useState(0);
  const pages = useRef(1);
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

  const showPage = useCallback((n: number) => {
    const el = outer.current;
    if (!el) return;
    el.scrollLeft = n * el.clientWidth;
    setPage(n);
  }, []);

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

  // Lay out, then go where we should be: a new target, a chapter edge, or the anchor.
  // biome-ignore lint/correctness/useExhaustiveDependencies: a font size change re-lays out
  useLayoutEffect(() => {
    const el = outer.current;
    if (!el || size.w === 0) return;
    pages.current = Math.max(1, Math.ceil(el.scrollWidth / el.clientWidth));
    if (seen.current !== target) {
      seen.current = target;
      anchor.current = target.index;
      const s = blocks[target.index]?.spine;
      if (s !== undefined && s !== spine) {
        setSpine(s);
        return;
      }
      reveal(target.index);
      onIndex(target.index);
      return;
    }
    if (edge.current) {
      if (layout === "scroll") el.scrollTop = 0;
      else showPage(edge.current === "first" ? 0 : pages.current - 1);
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
    blocks,
    first,
    reveal,
    showPage,
    lineBlock,
    onIndex,
  ]);

  const settle = useCallback(() => {
    const i = lineBlock();
    if (i === undefined) return;
    anchor.current = i;
    onIndex(i);
  }, [lineBlock, onIndex]);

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

  const turn = useCallback(
    (step: 1 | -1) => {
      const next = page + step;
      if (next < 0 || next >= pages.current) return toChapter(step);
      showPage(next);
      onManual();
      settle();
    },
    [page, showPage, toChapter, onManual, settle],
  );

  useEffect(() => {
    if (layout !== "paged") return;
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (
        e.defaultPrevented ||
        t.closest("input, [role=slider], [role=dialog]") ||
        // Space on a focused control presses it.
        (e.key === " " && t.closest("button, a, [role=button]"))
      )
        return;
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
  const onClick = (e: React.MouseEvent) => {
    const b = (e.target as HTMLElement).closest<HTMLElement>("[data-i]");
    if (b && !swipe.current?.moved) p.onPick(Number(b.dataset.i));
  };

  const paged = layout === "paged";
  const { wash, narrator, picked } = p;
  const maxImage = paged ? size.h * 0.9 : undefined;
  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <div
        ref={outer}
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
        {/* biome-ignore lint/a11y/useKeyWithClickEvents: tapping a paragraph is a pointer shortcut; keyboard picking is deferred (design.md) */}
        <article
          aria-label="Book text"
          onClick={onClick}
          className="hyphens-auto font-reading leading-[1.6] text-pretty [&_h2+p]:indent-0 [&>p:first-child]:indent-0"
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
              "absolute inset-y-0 w-[22%] focus-visible:bg-page-ink/5 focus-visible:outline-none",
              side,
            )}
          />
        ))}
    </div>
  );
});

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
