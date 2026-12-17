import { Button } from "@repo/ui/components/button";
import {
  Sheet,
  SheetClose,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@repo/ui/components/sheet";
import { cn } from "@repo/ui/lib/utils";
import { ChevronLeft, ChevronRight, X, ZoomIn, ZoomOut } from "lucide-react";
import { type ReactNode, type RefObject, useRef, useState } from "react";

export type Picture = { src: string; name: string };

const MAX_ZOOM = 5;
/** A swipe down this far, unzoomed, closes the view. */
const CLOSE_PX = 100;

/**
 * One of the chapter's pictures full screen (docs/ux.md, "Pictures while listening"): zoom,
 * pan, the others in the chapter, swipe down or Esc to close. `children`: the mini player, so
 * the audio carries on in view. `back`: where focus goes on close if what opened it is gone.
 */
export function PictureViewer({
  pictures,
  at,
  onAt,
  back,
  children,
}: {
  pictures: Picture[];
  /** The one open; null: closed. */
  at: number | null;
  onAt: (at: number | null) => void;
  back: RefObject<HTMLElement | null>;
  children: ReactNode;
}) {
  const picture = at === null ? undefined : pictures[at];
  // Without a trigger, the dialog hands focus back to nothing: back to what opened it.
  const opener = useRef<Element | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const step = (by: 1 | -1) =>
    at !== null && pictures[at + by] ? () => onAt(at + by) : undefined;
  return (
    <Sheet open={!!picture} onOpenChange={(open) => open || onAt(null)}>
      <SheetContent
        side="bottom"
        showCloseButton={false}
        onOpenAutoFocus={(e) => {
          opener.current = document.activeElement;
          // On the picture, so the keys zoom and step at once.
          e.preventDefault();
          box.current?.focus();
        }}
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          const to = opener.current?.isConnected
            ? opener.current
            : back.current;
          if (to instanceof HTMLElement) to.focus();
        }}
        className="h-dvh gap-0 border-0 bg-neutral-950 px-[env(safe-area-inset-left)] pt-[env(safe-area-inset-top)] pb-[max(0.75rem,env(safe-area-inset-bottom))] text-neutral-50 motion-reduce:data-[state=closed]:animate-none motion-reduce:data-[state=open]:animate-none"
      >
        {picture && at !== null && (
          <>
            <header className="flex items-center gap-1 p-2">
              <SheetClose asChild>
                <Button variant="ghost" size="icon-lg" aria-label="Close">
                  <X className="size-5" />
                </Button>
              </SheetClose>
              <div className="min-w-0 flex-1 text-center">
                <SheetTitle className="text-sm font-normal text-neutral-400">
                  Picture {at + 1} of {pictures.length} in this chapter
                </SheetTitle>
                <SheetDescription className="truncate text-sm text-neutral-50">
                  {picture.name}
                </SheetDescription>
              </div>
              <PrevNext step={step} />
            </header>
            <Zoomable
              box={box}
              at={at}
              picture={picture}
              onClose={() => onAt(null)}
              step={step}
            />
            <div className="mx-auto w-full max-w-xl px-3">{children}</div>
          </>
        )}
      </SheetContent>
    </Sheet>
  );
}

function PrevNext({
  step,
}: {
  step: (by: 1 | -1) => (() => void) | undefined;
}) {
  const prev = step(-1);
  const next = step(1);
  if (!prev && !next) return <div className="size-12" />;
  return (
    <div className="flex">
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Previous picture"
        disabled={!prev}
        onClick={prev}
      >
        <ChevronLeft className="size-5" />
      </Button>
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Next picture"
        disabled={!next}
        onClick={next}
      >
        <ChevronRight className="size-5" />
      </Button>
    </div>
  );
}

type View = { zoom: number; x: number; y: number };
const FIT: View = { zoom: 1, x: 0, y: 0 };

/**
 * The picture, fitted: pinch, double-tap, +/− or the buttons zoom; drag or the arrow keys pan
 * while zoomed, and unzoomed, a swipe down closes and ←/→ go to the others.
 */
function Zoomable({
  box,
  at,
  picture,
  onClose,
  step,
}: {
  box: RefObject<HTMLDivElement | null>;
  at: number;
  picture: Picture;
  onClose: () => void;
  step: (by: 1 | -1) => (() => void) | undefined;
}) {
  const [view, setView] = useState(FIT);
  // Each picture opens fitted; the box stays, so focus on it does too.
  const [viewed, setViewed] = useState(at);
  if (viewed !== at) {
    setViewed(at);
    setView(FIT);
  }
  // How far an unzoomed swipe down has gone.
  const [drag, setDrag] = useState(0);
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ dist: number; zoom: number } | null>(null);
  // Where a one-finger swipe started; null after a pinch until every finger lifts, so the
  // finger left on the glass doesn't close the view.
  const down = useRef<number | null>(null);

  /** Zoomed by `zoom`, panned by (dx, dy), kept within the picture's overflow. */
  const to = (zoom: number, dx = 0, dy = 0) =>
    setView((v) => {
      const z = Math.min(MAX_ZOOM, Math.max(1, zoom));
      const r = box.current?.getBoundingClientRect();
      const room = (n: number, size = 0) => {
        const max = ((z - 1) * size) / 2;
        return Math.min(max, Math.max(-max, n));
      };
      return {
        zoom: z,
        x: room(v.x + dx, r?.width),
        y: room(v.y + dy, r?.height),
      };
    });
  const end = (e: { pointerId: number }) => {
    pointers.current.delete(e.pointerId);
    pinch.current = null;
    if (drag > CLOSE_PX) onClose();
    setDrag(0);
  };
  const spread = () => {
    const [a, b] = [...pointers.current.values()];
    return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : 0;
  };

  return (
    <div className="relative flex min-h-0 flex-1">
      {/* Takes keys while focused: + and − zoom, the arrows pan or go to the others. */}
      <div
        ref={box}
        role="application"
        // biome-ignore lint/a11y/noNoninteractiveTabindex: an application takes keys, so focus
        tabIndex={0}
        aria-label={`${picture.name}. Plus and minus zoom; the arrow keys pan, or go to the other pictures.`}
        className="flex min-w-0 flex-1 touch-none items-center justify-center overflow-hidden outline-none select-none focus-visible:ring-2 focus-visible:ring-ring"
        onPointerDown={(e) => {
          pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
          down.current = pointers.current.size === 1 ? e.clientY : null;
          pinch.current =
            pointers.current.size === 2
              ? { dist: spread(), zoom: view.zoom }
              : null;
        }}
        onPointerMove={(e) => {
          const last = pointers.current.get(e.pointerId);
          if (!last) return;
          pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
          if (pinch.current)
            to((pinch.current.zoom * spread()) / pinch.current.dist);
          else if (view.zoom > 1)
            to(view.zoom, e.clientX - last.x, e.clientY - last.y);
          else if (down.current !== null)
            setDrag(Math.max(0, e.clientY - down.current));
        }}
        onPointerUp={end}
        onPointerCancel={end}
        // No pointer capture: a swipe that leaves the picture ends there.
        onPointerLeave={end}
        onDoubleClick={() =>
          setView(view.zoom > 1 ? FIT : { ...FIT, zoom: 2.5 })
        }
        onKeyDown={(e) => {
          const pan = {
            ArrowLeft: [40, 0],
            ArrowRight: [-40, 0],
            ArrowUp: [0, 40],
            ArrowDown: [0, -40],
          }[e.key];
          if (e.key === "+" || e.key === "=") to(view.zoom * 1.5);
          else if (e.key === "-") to(view.zoom / 1.5);
          else if (pan && view.zoom > 1) to(view.zoom, pan[0], pan[1]);
          else if (e.key === "ArrowLeft") step(-1)?.();
          else if (e.key === "ArrowRight") step(1)?.();
          else return;
          e.preventDefault();
        }}
      >
        <img
          src={picture.src}
          alt={picture.name}
          draggable={false}
          className={cn(
            "max-h-full max-w-full bg-white", // line art is often transparent ink
            // Follows the finger as it moves; eases back otherwise.
            pointers.current.size === 0 && "motion-safe:transition-transform",
          )}
          style={{
            transform: `translate(${view.x}px, ${view.y + drag}px) scale(${view.zoom})`,
            opacity: 1 - drag / (CLOSE_PX * 4),
          }}
        />
      </div>
      <div className="absolute right-2 bottom-2 flex rounded-full bg-neutral-950/70">
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Zoom out"
          disabled={view.zoom <= 1}
          onClick={() => to(view.zoom / 1.5)}
        >
          <ZoomOut className="size-5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Zoom in"
          disabled={view.zoom >= MAX_ZOOM}
          onClick={() => to(view.zoom * 1.5)}
        >
          <ZoomIn className="size-5" />
        </Button>
      </div>
    </div>
  );
}
