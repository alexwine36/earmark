import type { Mode, State } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { LandingBar } from "@repo/ui/components/landing-bar";
import { ModeSwitch } from "@repo/ui/components/mode-switch";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@repo/ui/components/sheet";
import { Switch } from "@repo/ui/components/switch";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import { ArrowDown, ArrowLeft, Play } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { type Settings, usePositionSaver, useSettings } from "./book-hooks";
import {
  chapterTitle,
  readPercent,
  savedMs,
  spineRanges,
  startIndex,
  through,
  unavailable,
} from "./book-state";
import type {
  BlockMap,
  BookDetail,
  ContentBlock,
  DataClient,
  Position,
} from "./client";
import { MiniPlayer, minutes, PlayerView, SpeedButton } from "./player";
import { Reader, type Wash } from "./reader";
import {
  blockAt,
  chapterSpan,
  LEAD_MS,
  listenStart,
  readLanding,
  timedStep,
  timeOf,
} from "./sync";
import { type Player, usePlayerState } from "./use-player";

export { DEFAULT_SETTINGS, SETTINGS_KEY } from "./book-hooks";

/** Makes the player for a book's audio files (`audioMs`: each file's duration). */
export type CreatePlayer = (bookId: string, audioMs: number[]) => Player;

type BookScreenProps = {
  client: DataClient;
  createPlayer: CreatePlayer;
  bookId: string;
  /** The mode to open in; the position decides where. */
  mode?: Mode;
  onBack: () => void;
};

type Loaded = {
  book: BookDetail;
  blocks: ContentBlock[];
  map: BlockMap | null;
  position: Position | null;
};

/** One book, read or listened to: the reader, the player and the switch between them. */
export function BookScreen({
  client,
  createPlayer,
  bookId,
  mode,
  onBack,
}: BookScreenProps) {
  const [data, setData] = useState<Loaded>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    let live = true;
    Promise.all([
      client.getBook(bookId),
      client.getContent(bookId),
      client.getMap(bookId),
      client.getPosition(bookId),
    ]).then(
      ([book, blocks, map, position]) =>
        live && setData({ book, blocks, map, position }),
      (e: unknown) => live && setError(String(e)),
    );
    return () => {
      live = false;
    };
  }, [client, bookId]);

  if (error)
    return (
      <div className="mx-auto max-w-xl p-5">
        <p role="alert" className="text-destructive">
          Couldn't open this book: {error}
        </p>
        <Button variant="secondary" className="mt-4" onClick={onBack}>
          <ArrowLeft />
          Library
        </Button>
      </div>
    );
  if (!data)
    return <p className="p-5 text-muted-foreground">Opening the book…</p>;
  return (
    <Book
      client={client}
      createPlayer={createPlayer}
      bookId={bookId}
      data={data}
      initialMode={mode ?? "read"}
      onBack={onBack}
    />
  );
}

/** The bar after an uncertain switch, and which way the switch went. */
type Bar = { dir: Mode; kind: State; index: number; key: number };

const BAR_TEXT: Record<Mode, Record<string, [string, string]>> = {
  listen: {
    guessed: ["Close match.", "Started a few seconds early."],
    unresolved: [
      "This part isn't synced yet.",
      "Started at the last sure point.",
    ],
  },
  read: {
    guessed: ["Close match.", "The narrator is in the highlighted part."],
    unresolved: ["Synced up to here.", "The narrator is a little further on."],
  },
};

const barFor = (dir: Mode, l: { kind: State; index: number }): Bar | null =>
  l.kind === "anchored" ? null : { dir, ...l, key: Date.now() };

function Book({
  client,
  createPlayer,
  bookId,
  data,
  initialMode,
  onBack,
}: {
  client: DataClient;
  createPlayer: CreatePlayer;
  bookId: string;
  data: Loaded;
  initialMode: Mode;
  onBack: () => void;
}) {
  const { book, blocks, map, position } = data;
  const [settings, setSettings] = useSettings();
  const [settingsOpen, setSettingsOpen] = useState(false);

  const [player] = useState(() => createPlayer(bookId, book.audioMs));
  useEffect(() => () => player.release(), [player]);
  const playing = usePlayerState(player, (p) => p.playing);
  const totalMs = book.audioMs.reduce((a, b) => a + b, 0);
  const spines = useMemo(() => blocks.map((b) => b.spine), [blocks]);
  const ranges = useMemo(() => spineRanges(blocks), [blocks]);
  const assetUrl = useCallback(
    (href: string) => client.assetUrl(bookId, href),
    [client, bookId],
  );

  const [first] = useState(() => startIndex(blocks, position));
  const [mode, setMode] = useState(initialMode);
  const [index, setIndex] = useState(first);
  const [target, setTarget] = useState({ index: first });
  const [picked, setPicked] = useState<number>();
  const [wash, setWash] = useState<Wash | null>(null);
  const [bar, setBar] = useState<Bar | null>(null);
  const [following, setFollowing] = useState(true);

  // Re-renders on a block change only, not on every playback tick.
  const nowIndex = usePlayerState(player, (p) =>
    map ? Math.max(0, blockAt(map, p.ms)) : index,
  );
  const followAlong = mode === "read" && settings.follow && playing;

  const listenFrom = (start: { ms: number; kind: State; index: number }) => {
    player.seek(start.ms, true);
    setBar(barFor("listen", start));
  };

  // Restore the audio position once. Opening in Listen from a place read last goes
  // through the switch (lead-in, early start, bar); from a place listened to, it resumes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: on open only
  useEffect(() => {
    if (book.audioMs.length === 0) return;
    const start = map && listenStart(map, first);
    if (initialMode === "listen" && position?.mode !== "listen" && start)
      listenFrom(start);
    else
      player.seek(position?.ms ?? timeOf(map, first), initialMode === "listen");
  }, []);

  // A tapped paragraph is "here" for 10 s.
  useEffect(() => {
    if (picked === undefined) return;
    const t = setTimeout(() => setPicked(undefined), 10_000);
    return () => clearTimeout(t);
  }, [picked]);

  // Follow-along: the page follows the narrator until the reader turns it by hand.
  useEffect(() => {
    if (followAlong && following) setTarget({ index: nowIndex });
  }, [followAlong, following, nowIndex]);

  const at = mode === "listen" ? nowIndex : index;
  usePositionSaver(
    client,
    bookId,
    () => {
      const b = blocks[at];
      if (!b) return null;
      return {
        blockId: b.id,
        ms: Math.round(savedMs(mode, map, at, player.ms, position)),
        mode,
        updatedAt: Date.now(),
      };
    },
    `${mode}:${at}`,
    mode,
  );

  const here = picked ?? index;
  const start = map ? listenStart(map, here) : null;

  const toListen = () => {
    if (!start) return;
    listenFrom(start);
    setPicked(undefined);
    setWash(null);
    setMode("listen");
  };

  const toRead = () => {
    // Decision 1: switching to Read pauses, unless follow-along is on.
    if (!settings.follow) player.pause();
    const l = map && readLanding(map, player.ms);
    if (l) {
      setTarget({ index: l.index });
      setWash(l);
      setBar(barFor("read", l));
    }
    setFollowing(true);
    setMode("read");
  };

  // ‹ Earlier / Later ›: one block each way.
  const nudge = (step: 1 | -1) => {
    if (!bar || !map) return;
    const i = timedStep(map, bar.index, step);
    if (bar.dir === "listen")
      player.seek(Math.max(0, timeOf(map, i) - LEAD_MS));
    else {
      setTarget({ index: i });
      setWash({ kind: "anchored", index: i, lo: i, hi: i });
    }
    setBar({ ...bar, index: i, key: Date.now() });
  };
  const hideBar = useCallback(() => setBar(null), []);

  const onManual = useCallback(() => {
    setWash(null);
    setFollowing(false);
  }, []);

  const paragraph = (step: 1 | -1) => {
    if (!map) return;
    const i = timedStep(map, nowIndex, step);
    player.seek(Math.max(0, timeOf(map, i) - LEAD_MS));
    setFollowing(true);
  };

  const cur = mode === "read" ? index : nowIndex;
  const span = map
    ? chapterSpan(spines, map, cur, totalMs)
    : ([0, totalMs] as [number, number]);

  const barEl = bar && (
    <LandingBar
      tone={bar.kind === "guessed" ? "guessed" : "unresolved"}
      resetKey={bar.key}
      onDismiss={hideBar}
      onEarlier={bar.kind === "guessed" ? () => nudge(-1) : undefined}
      onLater={() => nudge(1)}
    >
      <b className="font-semibold">{BAR_TEXT[bar.dir][bar.kind]?.[0]}</b>{" "}
      {BAR_TEXT[bar.dir][bar.kind]?.[1]}
    </LandingBar>
  );

  return (
    <div
      data-page={settings.page}
      className="flex h-dvh flex-col bg-page text-page-ink"
    >
      <header className="flex h-14 shrink-0 items-center gap-1 px-2">
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Back to library"
          onClick={onBack}
        >
          <ArrowLeft className="size-5" />
        </Button>
        <div className="min-w-0 flex-1 text-center">
          <h1 className="truncate text-sm font-semibold">{book.title}</h1>
          <div className="truncate text-xs text-page-muted">
            {chapterTitle(blocks, cur)}
          </div>
        </div>
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Reading settings"
          onClick={() => setSettingsOpen(true)}
          className="font-reading text-lg"
        >
          Aa
        </Button>
      </header>

      {mode === "read" ? (
        <Reader
          blocks={blocks}
          ranges={ranges}
          assetUrl={assetUrl}
          layout={settings.layout}
          fontSize={settings.fontSize}
          target={target}
          onIndex={setIndex}
          onManual={onManual}
          onPick={setPicked}
          picked={picked}
          wash={wash}
          narrator={followAlong ? nowIndex : undefined}
        />
      ) : (
        <PlayerView
          player={player}
          prev={blocks[nowIndex - 1]?.text}
          now={blocks[nowIndex]?.text}
          next={blocks[nowIndex + 1]?.text}
          through={(ms) => through(map, nowIndex, ms)}
          span={span}
          fontSize={settings.fontSize}
          onParagraph={paragraph}
          onRead={toRead}
          notice={barEl}
        />
      )}

      <footer className="relative flex shrink-0 flex-col items-center gap-2 px-3 pt-2 pb-5">
        {mode === "read" && barEl && (
          <div className="absolute right-3 bottom-full left-3 mx-auto max-w-xl">
            {barEl}
          </div>
        )}
        {followAlong && !following && (
          <Pill
            onClick={() => {
              setFollowing(true);
              setTarget({ index: nowIndex });
            }}
          >
            Back to narrator
            <ArrowDown className="size-4" />
          </Pill>
        )}
        {followAlong && picked !== undefined && map && (
          <Pill
            onClick={() => {
              player.seek(listenStart(map, picked)?.ms ?? player.ms);
              setPicked(undefined);
              setFollowing(true);
            }}
          >
            <Play className="size-4 fill-current" />
            From here
          </Pill>
        )}
        <div className="mx-auto flex w-full max-w-xl items-center justify-between gap-3">
          {followAlong ? (
            <MiniPlayer
              player={player}
              chapterEnd={span[1]}
              onOpen={() => setMode("listen")}
              onParagraph={paragraph}
            />
          ) : (
            <>
              {mode === "read" ? (
                <div className="pl-3 text-xs text-page-muted tabular-nums">
                  {readPercent(index, blocks.length)}%
                  {map &&
                    ` · ${minutes(span[1] - timeOf(map, index))} left in chapter`}
                </div>
              ) : (
                <SpeedButton player={player} />
              )}
              <ModeSwitch
                to={mode === "read" ? "listen" : "read"}
                unavailable={
                  mode === "read" ? unavailable(book, map, here) : undefined
                }
                onSwitch={mode === "read" ? toListen : toRead}
              />
            </>
          )}
        </div>
      </footer>

      <ReaderSettings
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        settings={settings}
        onChange={setSettings}
      />
    </div>
  );
}

function Pill({
  onClick,
  children,
}: {
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <Button
      variant="pill"
      size="sm"
      onClick={onClick}
      className="h-9 bg-page-ink px-3.5 text-page hover:bg-page-ink"
    >
      {children}
    </Button>
  );
}

const PAGES: { value: Settings["page"]; label: string }[] = [
  { value: "day", label: "Day" },
  { value: "sepia", label: "Sepia" },
  { value: "dusk", label: "Dusk" },
  { value: "night", label: "Night" },
];

function ReaderSettings({
  open,
  onOpenChange,
  settings,
  onChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  settings: Settings;
  onChange: (s: Partial<Settings>) => void;
}) {
  const size = (d: number) =>
    onChange({ fontSize: Math.min(30, Math.max(15, settings.fontSize + d)) });
  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="bottom"
        className="mx-auto max-w-xl rounded-t-2xl px-5 pt-5 pb-9"
      >
        <SheetTitle className="text-lg">Reading settings</SheetTitle>
        <SheetDescription className="sr-only">
          Page color, text size, layout and playback while reading.
        </SheetDescription>
        <fieldset>
          <legend className="mb-2 text-sm font-semibold">Page</legend>
          <ToggleGroup
            type="single"
            aria-label="Page"
            value={settings.page}
            onValueChange={(v) =>
              v && onChange({ page: v as Settings["page"] })
            }
          >
            {PAGES.map((p) => (
              <ToggleGroupItem
                key={p.value}
                value={p.value}
                data-page={p.value}
                className="h-14 flex-col gap-0 border bg-page text-page-ink hover:bg-page data-[state=on]:bg-page data-[state=on]:text-page-ink data-[state=on]:outline-2 data-[state=on]:outline-offset-2 data-[state=on]:outline-primary"
              >
                <span className="font-reading text-lg">Aa</span>
                <span className="text-xs">{p.label}</span>
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </fieldset>
        <fieldset>
          <legend className="mb-2 text-sm font-semibold">Text size</legend>
          <div className="flex items-center gap-2">
            <Button
              variant="secondary"
              className="flex-1 font-reading"
              aria-label="Smaller text"
              onClick={() => size(-1)}
            >
              A−
            </Button>
            <output className="w-14 text-center text-sm tabular-nums">
              {settings.fontSize} px
            </output>
            <Button
              variant="secondary"
              className="flex-1 font-reading text-lg"
              aria-label="Larger text"
              onClick={() => size(1)}
            >
              A+
            </Button>
          </div>
        </fieldset>
        <fieldset>
          <legend className="mb-2 text-sm font-semibold">Layout</legend>
          <ToggleGroup
            type="single"
            aria-label="Layout"
            value={settings.layout}
            onValueChange={(v) =>
              v && onChange({ layout: v as Settings["layout"] })
            }
          >
            <ToggleGroupItem value="paged">Pages</ToggleGroupItem>
            <ToggleGroupItem value="scroll">Scrolling</ToggleGroupItem>
          </ToggleGroup>
        </fieldset>
        <div className="flex items-start gap-3">
          <Switch
            id="follow-along"
            checked={settings.follow}
            onCheckedChange={(follow) => onChange({ follow })}
            aria-describedby="follow-along-detail"
            className="mt-0.5"
          />
          <label htmlFor="follow-along">
            <span className="block font-medium">Keep playing while I read</span>
            <span
              id="follow-along-detail"
              className="block text-sm text-muted-foreground"
            >
              Switching to Read keeps the narrator going, and the page follows
              along.
            </span>
          </label>
        </div>
      </SheetContent>
    </Sheet>
  );
}
