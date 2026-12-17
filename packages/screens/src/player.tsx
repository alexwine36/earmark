import type { Tint } from "@repo/bindings";
import { BookCover } from "@repo/ui/components/book-cover";
import { Button } from "@repo/ui/components/button";
import { ModeSwitch } from "@repo/ui/components/mode-switch";
import { Progress } from "@repo/ui/components/progress";
import { Slider } from "@repo/ui/components/slider";
import { cn } from "@repo/ui/lib/utils";
import {
  ArrowLeft,
  Image,
  Moon,
  Pause,
  PilcrowLeft,
  PilcrowRight,
  Play,
  RotateCcw,
  RotateCw,
} from "lucide-react";
import {
  type CSSProperties,
  type ReactNode,
  type Ref,
  useCallback,
  useEffect,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
} from "react";
import { tintStyle, useTint } from "./appearance";
import type { BlockMap, Position } from "./client";
import { type Picture, PictureViewer } from "./picture-viewer";
import { SettingsButton } from "./reader";
import { resumeAt } from "./sync";
import {
  BACK_MS,
  FORWARD_MS,
  type Player,
  skip,
  usePlayerState,
} from "./use-player";

/** 1:05 or 1:02:05. */
export function clock(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** "12 min", "1 h 15 min", "2 h" or "less than a minute". */
export function minutes(ms: number) {
  const m = Math.round(ms / 60_000);
  if (m < 1) return "less than a minute";
  const h = Math.floor(m / 60);
  return h ? `${h} h${m % 60 ? ` ${m % 60} min` : ""}` : `${m} min`;
}

/** Real time from audio time `ms` to `end`, at playback `rate`. */
export function leftMs(end: number, ms: number, rate: number) {
  return Math.max(0, (end - ms) / (rate || 1));
}

/** How far `el` is from the top of `box`'s scrolled content, in px. */
const topIn = (box: Element, el: Element) =>
  box.scrollTop +
  el.getBoundingClientRect().top -
  box.getBoundingClientRect().top;

/** The strong button on the tint (docs/ux.md, "Cover tint"). */
/** Where the sentence (or a paragraph without one) scrolls to in the "now" box. */
const NOW_MARGIN = "scroll-mt-3 @3xl:scroll-mt-[calc(2lh+0.75rem)]";

/** A picture reached takes the cover's place after this long, unless Show comes first. */
const SHOW_AFTER_MS = 4000;

const TINT_BUTTON =
  "bg-tint-button text-tint-button-foreground hover:bg-tint-button/90";

function PlayPause({
  player,
  big,
  ref,
}: {
  player: Player;
  big?: boolean;
  ref?: Ref<HTMLButtonElement>;
}) {
  const playing = usePlayerState(player, (p) => p.playing);
  const Icon = playing ? Pause : Play;
  return (
    <Button
      ref={ref}
      variant={big ? "pill" : "ghost"}
      size="icon-lg"
      aria-label={playing ? "Pause" : "Play"}
      onClick={playing ? player.pause : player.play}
      className={cn(big && ["size-[72px] shadow-none", TINT_BUTTON])}
    >
      <Icon className={cn("fill-current", big ? "size-8" : "size-5")} />
    </Button>
  );
}

type PlayerViewProps = {
  player: Player;
  title: string;
  author: string;
  /** The cover image's URL; without one, the generated cover. */
  cover?: string;
  tint: Tint | null | undefined;
  chapter?: string;
  /** The narrator's paragraph in sentences, `at` the one being read now (-1: none), between the paragraphs around it. */
  now: { before: string; sentences: string[]; at: number; after: string };
  /** The chapter's [start, end) in ms. */
  span: [number, number];
  /** How far through the book, 0–100: the bar along the bottom edge (the cover's, mini). */
  progress: number;
  fontSize: number;
  onBack: () => void;
  /** Switches to reading; none for a book without text, which hides Read. */
  onRead?: () => void;
  onSettings: () => void;
  /** The bookmark control, beside Aa. */
  bookmark: ReactNode;
  sleep: ReturnType<typeof useSleep>;
  /** The landing bar, above the scrubber so it never covers the transport. */
  notice?: ReactNode;
  /**
   * The chapter's pictures (docs/ux.md, "Pictures while listening"): `last`, the last one the
   * narrator reached (-1: none); `on`, whether the narrator is still at it.
   */
  pictures: { list: Picture[]; last: number; on: boolean };
  /** The mini player under a full-screen picture, which `onOpen` closes. */
  mini: (onOpen: () => void) => ReactNode;
};

/** Listen mode, tinted from the cover (docs/ux.md, "Design push decisions"). */
export function PlayerView(p: PlayerViewProps) {
  const { player, span } = p;
  const error = usePlayerState(player, (pl) => pl.error);
  const { before, sentences, at, after } = p.now;
  const coverOf = (className: string) => (
    <BookCover
      title={p.title}
      author={p.author}
      src={p.cover}
      style={tintStyle(p.tint, true)}
      className={className}
    />
  );
  const { list, last: reached, on } = p.pictures;
  const picture = list[reached];
  // The picture that took the cover's place, by its src: after a few seconds, or on Show.
  const [shown, setShown] = useState<string>();
  const showing = on && picture !== undefined && shown === picture.src;
  const [open, setOpen] = useState<number | null>(null);
  // A new chapter, a new list: the open one's index would point at another picture.
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when the list changes
  useEffect(() => setOpen(null), [list]);
  const card = useRef<HTMLDivElement>(null);
  const shownButton = useRef<HTMLButtonElement>(null);
  const playButton = useRef<HTMLButtonElement>(null);
  const refocus = useRef(false);
  const show = useCallback((src: string) => {
    // Focus in the card goes on to the picture that replaces it.
    refocus.current = !!card.current?.contains(document.activeElement);
    setShown(src);
  }, []);
  // By src, and only while the narrator is at it.
  const src = on ? picture?.src : undefined;
  useEffect(() => {
    // Out of its window it's forgotten: back at it, the card comes first again.
    if (!src) {
      setShown(undefined);
      return;
    }
    const t = setTimeout(() => show(src), SHOW_AFTER_MS);
    return () => clearTimeout(t);
  }, [src, show]);
  useEffect(() => {
    if (showing && refocus.current) shownButton.current?.focus();
    refocus.current = false;
  }, [showing]);
  // Kept mounted so focus on it isn't lost. Scrolled by hand: scrollIntoView would scroll the page too.
  const nowBox = useRef<HTMLDivElement>(null);
  const paragraph = useRef<HTMLSpanElement>(null);
  // The paragraph read last, and where it was in the box.
  const last = useRef({ text: "", top: 0 });
  const text = sentences.join("");
  // When the narrator moves on, the paragraph read last becomes the one before (or after):
  // follow it at once, before paint, so the text doesn't jump; then glide to the sentence.
  // The column's room above and below lets it always scroll that far; the browser's own scroll
  // anchoring is off, as it holds on to text nodes React rewrites in place.
  useLayoutEffect(() => {
    const box = nowBox.current;
    if (!box || !paragraph.current) return;
    const was = last.current;
    const moved =
      was.text !== text &&
      [...(paragraph.current.parentElement?.children ?? [])].find(
        (el) =>
          was.text &&
          el.textContent === was.text &&
          el.getClientRects().length > 0,
      );
    if (moved)
      box.scrollTo({
        top: box.scrollTop + topIn(box, moved) - was.top,
        behavior: "instant",
      });
    last.current = { text, top: topIn(box, paragraph.current) };
  });
  // Each sentence (with none, the paragraph) is scrolled to its scroll margin.
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when the sentence changes
  useEffect(() => {
    const box = nowBox.current;
    const mark = box?.querySelector("mark") ?? paragraph.current;
    if (!box || !mark) return;
    box.scrollTo({
      top:
        topIn(box, mark) -
        Number.parseFloat(getComputedStyle(mark).scrollMarginTop),
    });
  }, [at, sentences]);

  return (
    <div
      className="tint @container fullscreen-safe flex flex-col bg-tint text-tint-foreground"
      style={useTint(p.tint)}
    >
      <header className="flex h-14 shrink-0 items-center justify-between px-2">
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Back to the book"
          onClick={p.onBack}
        >
          <ArrowLeft className="size-5" />
        </Button>
        <div className="flex">
          {p.bookmark}
          <SettingsButton onClick={p.onSettings} />
        </div>
      </header>
      <div className="mx-auto flex min-h-0 w-full max-w-xl flex-1 flex-col px-7 pb-7 @3xl:max-w-3xl">
        <div className="flex min-h-0 flex-1 justify-center py-2">
          {showing ? (
            <button
              ref={shownButton}
              type="button"
              aria-label={`Open the picture full screen: ${picture.name}`}
              onClick={() => setOpen(reached)}
              className="flex max-h-96 w-full min-w-0 items-center justify-center motion-safe:animate-in motion-safe:fade-in-0 @3xl:max-h-72"
            >
              {/* On white: line art is often transparent ink that a dark ground would hide. */}
              <img
                src={picture.src}
                alt=""
                className="max-h-full max-w-full rounded-[3px] bg-white shadow-xl"
              />
            </button>
          ) : (
            <div className="relative flex max-h-96 @3xl:max-h-72">
              {coverOf("shadow-xl")}
              {/* Once the narrator has moved on, until the chapter ends. */}
              {picture && !on && (
                <Button
                  size="sm"
                  onClick={() => setOpen(reached)}
                  className={cn("absolute right-2 bottom-2", TINT_BUTTON)}
                >
                  <Image />
                  Picture
                </Button>
              )}
            </div>
          )}
        </div>
        <div
          className={cn(
            "mt-5 flex items-center justify-center gap-3",
            showing ? "text-left" : "text-center",
          )}
        >
          {showing && coverOf("w-9")}
          <div className="min-w-0">
            <div className="truncate text-sm text-tint-muted-foreground">
              {p.chapter}
            </div>
            <h1 className="truncate font-reading text-xl">{p.title}</h1>
          </div>
        </div>
        {/* Said once per picture, not on every tick. */}
        <p aria-live="polite" className="sr-only">
          {on && picture ? `Picture: ${picture.name}` : ""}
        </p>
        {/* Under the title, taking the cover's room: never over the controls. */}
        {on && picture && !showing && (
          <div
            ref={card}
            className="mt-3 flex shrink-0 items-center gap-3 rounded-xl bg-accent p-2 motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-bottom-2"
          >
            <img
              src={picture.src}
              alt=""
              className="size-12 shrink-0 rounded-md bg-white object-cover"
            />
            <div className="min-w-0 flex-1">
              <div className="text-xs text-tint-muted-foreground">Picture</div>
              <div className="truncate text-sm">{picture.name}</div>
            </div>
            <Button
              size="sm"
              onClick={() => show(picture.src)}
              className={TINT_BUTTON}
            >
              Show
            </Button>
          </div>
        )}
        {/* A box of fixed height, so nothing moves when the sentence changes. On a phone, the
            sentence alone in four lines (at most 35% of the screen), from its top; with room,
            a column of up to ten lines in larger type, the paragraphs around it muted, the
            sentence two lines down, gliding there. A longer one scrolls between fades. */}
        <div
          ref={nowBox}
          className="mt-1 h-[min(calc(4lh+1.5rem),35dvh)] shrink-0 overflow-y-auto py-3 font-reading text-(length:--now) leading-snug [mask-image:linear-gradient(transparent,black_0.75rem,black_calc(100%-0.75rem),transparent)] @3xl:h-[min(calc(10lh+1.5rem),40dvh)] @3xl:motion-safe:scroll-smooth [overflow-anchor:none] @3xl:text-[length:calc(var(--now)*1.2)]"
          style={{ "--now": `${p.fontSize * 1.25}px` } as CSSProperties}
        >
          <button
            type="button"
            title="Read from here"
            onClick={p.onRead}
            className="w-full text-pretty italic text-tint-muted-foreground @3xl:pt-[2lh] @3xl:pb-[10lh] @3xl:text-left"
          >
            <span aria-hidden className="mb-[0.5lh] hidden @3xl:block">
              {before}
            </span>
            {/* No sentence (a skipped paragraph): all of it, none marked as the one read. */}
            <span ref={paragraph} className={cn(NOW_MARGIN, "@3xl:block")}>
              {at < 0 ? (
                text
              ) : (
                <>
                  <span aria-hidden className="hidden @3xl:inline">
                    {sentences.slice(0, at).join("")}
                  </span>
                  <mark
                    className={cn(
                      NOW_MARGIN,
                      "bg-transparent text-tint-foreground",
                    )}
                  >
                    {sentences[at]}
                  </mark>
                  <span aria-hidden className="hidden @3xl:inline">
                    {sentences.slice(at + 1).join("")}
                  </span>
                </>
              )}
            </span>
            <span aria-hidden className="mt-[0.5lh] hidden @3xl:block">
              {after}
            </span>
          </button>
        </div>
        {error && (
          <p role="alert" className="pt-2 text-sm text-destructive">
            {error}
          </p>
        )}
        {p.notice && <div className="pt-2">{p.notice}</div>}
        <Scrubber player={player} span={span} />
        <div className="mt-3 flex items-center justify-between">
          <SpeedButton player={player} />
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label="Back 15 seconds"
            onClick={() => skip(player, -BACK_MS)}
          >
            <RotateCcw className="size-5" />
          </Button>
          <PlayPause player={player} big ref={playButton} />
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label="Forward 30 seconds"
            onClick={() => skip(player, FORWARD_MS)}
          >
            <RotateCw className="size-5" />
          </Button>
          <SleepButton
            player={player}
            sleep={p.sleep.sleep}
            onCycle={p.sleep.cycle}
          />
        </div>
        {p.onRead && (
          <div className="mt-4 flex justify-end">
            <ModeSwitch to="read" onSwitch={p.onRead} className={TINT_BUTTON} />
          </div>
        )}
      </div>
      <Progress
        aria-label="Through the book"
        value={p.progress}
        // Above the home indicator on a phone (0 on a desktop).
        className="absolute inset-x-0 bottom-[env(safe-area-inset-bottom)] h-1 rounded-none"
      />
      <PictureViewer pictures={list} at={open} onAt={setOpen} back={playButton}>
        {p.mini(() => setOpen(null))}
      </PictureViewer>
    </div>
  );
}

/** The chapter slider and its times: the only part that changes on every tick. */
function Scrubber({
  player,
  span: [start, end],
}: {
  player: Player;
  span: [number, number];
}) {
  const ms = usePlayerState(player, (pl) => pl.ms);
  const [drag, setDrag] = useState<number | null>(null);
  const at = Math.min(Math.max(drag ?? ms, start), end);
  return (
    <div className="mt-5">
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
      <div className="mt-2 flex justify-between text-xs text-tint-muted-foreground tabular-nums">
        <span>{clock(at - start)}</span>
        <span>−{clock(end - at)}</span>
      </div>
    </div>
  );
}

const SPEEDS = [1, 1.2, 1.5, 2, 0.8];

function SpeedButton({ player }: { player: Player }) {
  const rate = usePlayerState(player, (p) => p.rate);
  const next = SPEEDS[(SPEEDS.indexOf(rate) + 1) % SPEEDS.length] ?? 1;
  return (
    <Button
      variant="ghost"
      aria-label={`Speed ${rate}×, change to ${next}×`}
      onClick={() => player.setRate(next)}
      className="h-10 tabular-nums"
    >
      {rate.toFixed(1)}×
    </Button>
  );
}

/**
 * Resuming after a pause goes back a little (`resumeAt`), however it resumes: the app, a
 * headset, the lock screen. A pause before this visit counts from `saved.pausedAt`, or, if
 * it was saved while playing (the page closed), from that save. A seek while paused (a
 * scrub, a switch) chose where to start: no rewind then. Gives when playback paused, null
 * while playing, to save with the position.
 */
export function useResumeRewind(
  player: Player,
  map: BlockMap | null,
  saved: Position | null,
) {
  const playing = usePlayerState(player, (p) => p.playing);
  const was = useRef(playing);
  const since =
    saved?.pausedAt ?? (saved?.mode === "listen" ? saved.updatedAt : null);
  const paused = useRef(since ? { at: since, ms: saved?.ms ?? 0 } : null);
  useEffect(() => {
    if (playing === was.current) return;
    was.current = playing;
    const p = paused.current;
    paused.current = playing ? null : { at: Date.now(), ms: player.ms };
    // Within a second: the last time update after the pause, not a seek.
    if (playing && p && Math.abs(player.ms - p.ms) < 1000)
      player.seek(resumeAt(map, player.ms, Date.now() - p.at), true);
  }, [playing, player, map]);
  return () => paused.current?.at ?? null;
}

const SLEEP = [15, 30, 60, "chapter"] as const;

/** `until`: wall-clock ms for minutes; audio ms for the end of the chapter. */
type Sleep = { i: number; until: number } | null;

/**
 * The sleep timer, kept by the book screen so it outlives the player: switching to Read with
 * follow-along keeps the narrator going, and the timer with it. Pauses when it runs out.
 * `chapterEnd`: the narrator's chapter's end; with none (no sync map), no "end of chapter".
 */
export function useSleep(player: Player, chapterEnd: number | undefined) {
  const [sleep, setSleep] = useState<Sleep>(null);
  const chapter = sleep !== null && SLEEP[sleep.i] === "chapter";
  // Past the chapter's end: 1 when playback just got there, 2 when a skip jumped over it.
  const past = usePlayerState(player, (p) =>
    !chapter || !sleep || p.ms < sleep.until
      ? 0
      : p.ms - sleep.until < 2000
        ? 1
        : 2,
  );

  useEffect(() => {
    if (!sleep) return;
    const stop = () => {
      player.pause();
      setSleep(null);
    };
    if (!chapter) {
      const t = setTimeout(stop, sleep.until - Date.now());
      return () => clearTimeout(t);
    }
    // A skip into the next chapter stops at its end instead.
    if (past === 2 && chapterEnd !== undefined && chapterEnd > sleep.until)
      setSleep({ ...sleep, until: chapterEnd });
    else if (past) stop();
  }, [sleep, chapter, past, chapterEnd, player]);

  const cycle = () => {
    const i = (sleep?.i ?? -1) + 1;
    const s = SLEEP[i];
    if (s === "chapter" && chapterEnd !== undefined)
      setSleep({ i, until: chapterEnd });
    else if (typeof s === "number")
      setSleep({ i, until: Date.now() + s * 60_000 });
    else setSleep(null);
  };
  return { sleep, cycle };
}

/** Off → 15 → 30 → 60 min → end of chapter → off, with the time left while it's set. */
function SleepButton({
  player,
  sleep,
  onCycle,
}: {
  player: Player;
  sleep: Sleep;
  onCycle: () => void;
}) {
  const [, tick] = useReducer((n: number) => n + 1, 0);
  const chapter = sleep !== null && SLEEP[sleep.i] === "chapter";
  // To the chapter's end: audio time at the playback speed.
  const audioLeft = usePlayerState(player, (pl) =>
    chapter && sleep ? leftMs(sleep.until, pl.ms, pl.rate) : 0,
  );
  const left = sleep ? (chapter ? audioLeft : sleep.until - Date.now()) : 0;

  useEffect(() => {
    if (!sleep || chapter) return;
    const t = setInterval(tick, 1000);
    return () => clearInterval(t);
  }, [sleep, chapter]);

  const label = sleep
    ? `Sleep timer, ${chapter ? "end of chapter" : `${SLEEP[sleep.i]} min`}, ${clock(left)} left`
    : "Sleep timer off";
  return (
    <Button
      variant="ghost"
      aria-label={`${label}. Change it.`}
      onClick={onCycle}
      className="h-10 min-w-10 tabular-nums"
    >
      <Moon className={cn("size-5", sleep && "fill-current")} />
      {sleep && clock(Math.max(0, left))}
    </Button>
  );
}

/** Compact transport while reading along (follow-along), in the cover tint. */
export function MiniPlayer({
  player,
  title,
  author,
  cover,
  tint,
  chapter,
  chapterEnd,
  progress,
  onOpen,
  onPrev,
  onNext,
}: Pick<
  PlayerViewProps,
  "player" | "title" | "author" | "cover" | "tint" | "chapter" | "progress"
> & {
  /** When the chapter ends, in ms, for the time left in it. */
  chapterEnd: number;
  onOpen: () => void;
  /** ‹¶ and ¶›; disabled when missing (the first or last synced paragraph, or no sync). */
  onPrev?: () => void;
  onNext?: () => void;
}) {
  // Minutes change rarely: re-render on those, not on every tick.
  const left = usePlayerState(player, (p) =>
    minutes(leftMs(chapterEnd, p.ms, p.rate)),
  );
  const rate = usePlayerState(player, (p) => p.rate);
  return (
    <div
      className="tint flex w-full items-center gap-1 rounded-2xl bg-tint p-1.5 text-tint-foreground shadow-pill"
      style={useTint(tint)}
    >
      <button
        type="button"
        onClick={onOpen}
        aria-label={`Open the player: ${chapter ?? title}, ${left} left`}
        className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
      >
        <BookCover
          title={title}
          author={author}
          src={cover}
          progress={progress}
          style={tintStyle(tint, true)}
          className="w-9"
        />
        <span className="min-w-0">
          <span className="block truncate text-sm font-semibold">
            {chapter ?? title}
          </span>
          <span className="block truncate text-xs text-tint-muted-foreground tabular-nums">
            {left} left · {rate.toFixed(1)}×
          </span>
        </span>
      </button>
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Previous paragraph"
        disabled={!onPrev}
        onClick={onPrev}
      >
        <PilcrowLeft className="size-5" />
      </Button>
      <PlayPause player={player} />
      <Button
        variant="ghost"
        size="icon-lg"
        aria-label="Next paragraph"
        disabled={!onNext}
        onClick={onNext}
      >
        <PilcrowRight className="size-5" />
      </Button>
    </div>
  );
}
