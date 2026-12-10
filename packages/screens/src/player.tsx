import { Button } from "@repo/ui/components/button";
import { Slider } from "@repo/ui/components/slider";
import {
  Pause,
  PilcrowLeft,
  PilcrowRight,
  Play,
  RotateCcw,
  RotateCw,
} from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { Player } from "./use-player";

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

type PlayerViewProps = {
  player: Player;
  prev?: string;
  now?: string;
  next?: string;
  /** How far the narrator is into the "now" block, 0–1. */
  through: number;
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
  const [drag, setDrag] = useState<number | null>(null);
  const at = Math.min(Math.max(drag ?? player.ms, start), end);
  const box = useRef<HTMLButtonElement>(null);
  const nowEl = useRef<HTMLParagraphElement>(null);

  // Follow the narrator through a paragraph taller than the view.
  useEffect(() => {
    const b = box.current;
    const n = nowEl.current;
    if (!b || !n) return;
    const room = Math.max(0, n.offsetHeight - b.clientHeight * 0.6);
    // Start the paragraph below the top fade, with the end of the last one above it.
    b.scrollTop = n.offsetTop - b.clientHeight * 0.2 + room * p.through;
  }, [p.through]);

  return (
    <div className="mx-auto flex min-h-0 w-full max-w-xl flex-1 flex-col">
      <button
        ref={box}
        type="button"
        onClick={p.onRead}
        aria-label="Read from here"
        className="relative flex min-h-0 flex-1 flex-col gap-5 overflow-hidden px-7 pt-6 pb-10 text-left font-reading [mask-image:linear-gradient(transparent,#000_14%,#000_80%,transparent)]"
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
      </button>
      {p.notice && <div className="px-3 pb-2">{p.notice}</div>}
      <div className="px-7 pt-3">
        <Slider
          aria-label="Position in chapter"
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
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Previous paragraph"
          onClick={() => p.onParagraph(-1)}
        >
          <PilcrowLeft className="size-5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Back 15 seconds"
          onClick={() => player.seek(Math.max(0, player.ms - 15_000))}
        >
          <RotateCcw className="size-5" />
        </Button>
        <button
          type="button"
          aria-label={player.playing ? "Pause" : "Play"}
          onClick={player.playing ? player.pause : player.play}
          className="grid size-[72px] place-items-center rounded-full bg-page-ink text-page transition-transform duration-150 ease-out-quint active:scale-[0.97] motion-reduce:transition-none"
        >
          {player.playing ? (
            <Pause className="size-8 fill-current" />
          ) : (
            <Play className="size-8 fill-current" />
          )}
        </button>
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Forward 30 seconds"
          onClick={() => player.seek(player.ms + 30_000)}
        >
          <RotateCw className="size-5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Next paragraph"
          onClick={() => p.onParagraph(1)}
        >
          <PilcrowRight className="size-5" />
        </Button>
      </div>
    </div>
  );
}

const SPEEDS = [1, 1.2, 1.5, 2, 0.8];

export function SpeedButton({ player }: { player: Player }) {
  const next = SPEEDS[(SPEEDS.indexOf(player.rate) + 1) % SPEEDS.length] ?? 1;
  return (
    <Button
      variant="ghost"
      aria-label={`Speed ${player.rate}×, change to ${next}×`}
      onClick={() => player.setRate(next)}
      className="tabular-nums"
    >
      {player.rate.toFixed(1)}×
    </Button>
  );
}

/** Compact transport while reading along (follow-along). */
export function MiniPlayer({
  player,
  detail,
  onOpen,
  onParagraph,
}: {
  player: Player;
  detail: string;
  onOpen: () => void;
  onParagraph: (step: 1 | -1) => void;
}) {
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
          {detail}
        </span>
      </button>
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Previous paragraph"
        onClick={() => onParagraph(-1)}
      >
        <PilcrowLeft className="size-5" />
      </Button>
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label={player.playing ? "Pause" : "Play"}
        onClick={player.playing ? player.pause : player.play}
      >
        {player.playing ? (
          <Pause className="size-5 fill-current" />
        ) : (
          <Play className="size-5 fill-current" />
        )}
      </Button>
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Next paragraph"
        onClick={() => onParagraph(1)}
      >
        <PilcrowRight className="size-5" />
      </Button>
    </div>
  );
}
