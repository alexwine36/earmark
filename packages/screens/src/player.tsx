import { Button } from "@repo/ui/components/button";
import { Slider } from "@repo/ui/components/slider";
import { cn } from "@repo/ui/lib/utils";
import {
  BookOpen,
  Pause,
  PilcrowLeft,
  PilcrowRight,
  Play,
  RotateCcw,
  RotateCw,
} from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { type Player, usePlayerState } from "./use-player";

/** 1:05 or 1:02:05. */
function clock(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** "12 min" or "less than a minute". */
export function minutes(ms: number) {
  const m = Math.round(ms / 60_000);
  return m < 1 ? "less than a minute" : `${m} min`;
}

function PlayPause({ player, big }: { player: Player; big?: boolean }) {
  const playing = usePlayerState(player, (p) => p.playing);
  const Icon = playing ? Pause : Play;
  return (
    <Button
      variant={big ? "pill" : "ghost"}
      size="icon-lg"
      aria-label={playing ? "Pause" : "Play"}
      onClick={playing ? player.pause : player.play}
      className={cn(
        big &&
          "size-[72px] bg-page-ink text-page shadow-none hover:bg-page-ink",
      )}
    >
      <Icon className={cn("fill-current", big ? "size-8" : "size-5")} />
    </Button>
  );
}

/** ¶‹ and ›¶ around the controls between them. */
function ParagraphButtons({
  onParagraph,
  children,
}: {
  onParagraph: (step: 1 | -1) => void;
  children: ReactNode;
}) {
  return (
    <>
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Previous paragraph"
        onClick={() => onParagraph(-1)}
      >
        <PilcrowLeft className="size-5" />
      </Button>
      {children}
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Next paragraph"
        onClick={() => onParagraph(1)}
      >
        <PilcrowRight className="size-5" />
      </Button>
    </>
  );
}

type PlayerViewProps = {
  player: Player;
  prev?: string;
  now?: string;
  next?: string;
  /** How far the narrator at `ms` is into the "now" block, 0–1. */
  through: (ms: number) => number;
  /** The chapter's [start, end) in ms. */
  span: [number, number];
  fontSize: number;
  onParagraph: (step: 1 | -1) => void;
  onRead: () => void;
  /** The landing bar, above the scrubber so it never covers the transport. */
  notice?: ReactNode;
};

/** Listen mode: the "now" text, the scrubber and the transport (docs/ux.md). */
export function PlayerView(p: PlayerViewProps) {
  const { player, span } = p;
  const [start, end] = span;
  const ms = usePlayerState(player, (pl) => pl.ms);
  const error = usePlayerState(player, (pl) => pl.error);
  const [drag, setDrag] = useState<number | null>(null);
  const at = Math.min(Math.max(drag ?? ms, start), end);
  const box = useRef<HTMLDivElement>(null);
  const nowEl = useRef<HTMLParagraphElement>(null);
  const through = p.through(ms);

  // Follow the narrator through a paragraph taller than the view.
  useEffect(() => {
    const b = box.current;
    const n = nowEl.current;
    if (!b || !n) return;
    const room = Math.max(0, n.offsetHeight - b.clientHeight * 0.6);
    // Start the paragraph below the top fade, with the end of the last one above it.
    b.scrollTop = n.offsetTop - b.clientHeight * 0.2 + room * through;
  }, [through]);

  return (
    <div className="mx-auto flex min-h-0 w-full max-w-xl flex-1 flex-col">
      {/* Tapping the text is a pointer shortcut for the "Read from here" button below. */}
      {/* biome-ignore lint/a11y/noStaticElementInteractions: the button below is the accessible control */}
      {/* biome-ignore lint/a11y/useKeyWithClickEvents: the button below is the accessible control */}
      <div
        ref={box}
        onClick={p.onRead}
        className="relative flex min-h-0 flex-1 cursor-pointer flex-col gap-5 overflow-hidden px-7 pt-6 pb-10 font-reading [mask-image:linear-gradient(transparent,#000_14%,#000_80%,transparent)]"
      >
        <p className="line-clamp-1 text-page-muted opacity-60">{p.prev}</p>
        <p
          ref={nowEl}
          className="leading-normal text-pretty"
          style={{ fontSize: p.fontSize * 1.25 }}
        >
          {p.now}
        </p>
        <p className="line-clamp-2 text-page-muted opacity-60">{p.next}</p>
      </div>
      <div className="flex justify-center pb-1">
        <Button variant="ghost" size="sm" onClick={p.onRead}>
          <BookOpen />
          Read from here
        </Button>
      </div>
      {error && (
        <p role="alert" className="px-7 pb-2 text-sm text-destructive">
          {error}
        </p>
      )}
      {p.notice && <div className="px-3 pb-2">{p.notice}</div>}
      <div className="px-7 pt-3">
        <Slider
          aria-label="Position in chapter"
          aria-valuetext={`${clock(at - start)} of ${clock(end - start)}`}
          min={start}
          max={Math.max(end, start + 1)}
          step={1000}
          value={[at]}
          onValueChange={([v]) => setDrag(v ?? null)}
          onValueCommit={([v]) => {
            setDrag(null);
            if (v !== undefined) player.seek(v);
          }}
        />
        <div className="mt-2 flex justify-between text-xs text-page-muted tabular-nums">
          <span>{clock(at - start)}</span>
          <span>−{clock(end - at)}</span>
        </div>
      </div>
      <div className="flex items-center justify-between px-5 pt-3">
        <ParagraphButtons onParagraph={p.onParagraph}>
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label="Back 15 seconds"
            onClick={() => player.seek(Math.max(0, player.ms - 15_000))}
          >
            <RotateCcw className="size-5" />
          </Button>
          <PlayPause player={player} big />
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label="Forward 30 seconds"
            onClick={() => player.seek(player.ms + 30_000)}
          >
            <RotateCw className="size-5" />
          </Button>
        </ParagraphButtons>
      </div>
    </div>
  );
}

const SPEEDS = [1, 1.2, 1.5, 2, 0.8];

export function SpeedButton({ player }: { player: Player }) {
  const rate = usePlayerState(player, (p) => p.rate);
  const next = SPEEDS[(SPEEDS.indexOf(rate) + 1) % SPEEDS.length] ?? 1;
  return (
    <Button
      variant="ghost"
      aria-label={`Speed ${rate}×, change to ${next}×`}
      onClick={() => player.setRate(next)}
      className="tabular-nums"
    >
      {rate.toFixed(1)}×
    </Button>
  );
}

/** Compact transport while reading along (follow-along). */
export function MiniPlayer({
  player,
  chapterEnd,
  onOpen,
  onParagraph,
}: {
  player: Player;
  /** When the chapter ends, in ms, for the time left in it. */
  chapterEnd: number;
  onOpen: () => void;
  onParagraph: (step: 1 | -1) => void;
}) {
  const ms = usePlayerState(player, (p) => p.ms);
  return (
    <div className="flex w-full items-center gap-1 rounded-2xl bg-[color-mix(in_oklch,var(--page)_88%,var(--page-ink))] p-1.5 shadow-pill">
      <button
        type="button"
        onClick={onOpen}
        className="min-w-0 flex-1 pl-2.5 text-left"
      >
        <span className="block truncate text-sm font-semibold">
          Following the narrator
        </span>
        <span className="block truncate text-xs opacity-70 tabular-nums">
          {minutes(chapterEnd - ms)} left in chapter
        </span>
      </button>
      <ParagraphButtons onParagraph={onParagraph}>
        <PlayPause player={player} />
      </ParagraphButtons>
    </div>
  );
}
