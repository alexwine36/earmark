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
import { cn } from "@repo/ui/lib/utils";
import { ArrowDown, ArrowLeft, Play } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import { usePlayer } from "./use-player";

type BookScreenProps = {
  client: DataClient;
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
export function BookScreen({ client, bookId, mode, onBack }: BookScreenProps) {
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
      ([book, blocks, map, position]) => {
        // A map from an older edition of the EPUB doesn't line up with its blocks.
        const fits = map?.blocks.length === blocks.length;
        if (live) setData({ book, blocks, map: fits ? map : null, position });
      },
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
      bookId={bookId}
      data={data}
      initialMode={mode ?? "read"}
      onBack={onBack}
    />
  );
}

type Settings = {
  page: "day" | "sepia" | "dusk" | "night";
  fontSize: number;
  layout: "paged" | "scroll";
  /** "Keep playing while I read": follow-along instead of pausing. */
  follow: boolean;
};

export const SETTINGS_KEY = "read-sync:reader";

function loadSettings(): Settings {
  const wide = globalThis.matchMedia?.("(min-width: 768px)").matches;
  const defaults: Settings = {
    page: "dusk",
    fontSize: wide ? 21 : 19,
    layout: "paged",
    follow: false,
  };
  try {
    return {
      ...defaults,
      ...JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}"),
    };
  } catch {
    return defaults;
  }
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

function Book({
  client,
  bookId,
  data,
  initialMode,
  onBack,
}: {
  client: DataClient;
  bookId: string;
  data: Loaded;
  initialMode: Mode;
  onBack: () => void;
}) {
  const { book, blocks, map, position } = data;
  const [settings, setSettingsState] = useState(loadSettings);
  const setSettings = (s: Partial<Settings>) => {
    const next = { ...settings, ...s };
    setSettingsState(next);
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(next));
  };
  const [settingsOpen, setSettingsOpen] = useState(false);

  const src = useCallback(
    (n: number) => client.audioUrl(bookId, n),
    [client, bookId],
  );
  const player = usePlayer(book.audioMs, src);
  const totalMs = book.audioMs.reduce((a, b) => a + b, 0);
  const spines = useMemo(() => blocks.map((b) => b.spine), [blocks]);

  const startIndex = Math.max(
    0,
    blocks.findIndex((b) => b.id === position?.blockId),
  );
  const [mode, setMode] = useState(initialMode);
  const [index, setIndex] = useState(startIndex);
  const [target, setTarget] = useState({ index: startIndex });
  const [picked, setPicked] = useState<number>();
  const [wash, setWash] = useState<Wash | null>(null);
  const [bar, setBar] = useState<Bar | null>(null);
  const [following, setFollowing] = useState(true);

  const nowIndex = map ? Math.max(0, blockAt(map, player.ms)) : index;
  const followAlong = mode === "read" && settings.follow && player.playing;

  // Restore the audio position once; opening in Listen starts playing.
  // biome-ignore lint/correctness/useExhaustiveDependencies: on open only
  useEffect(() => {
    if (book.audioMs.length === 0) return;
    player.seek(
      position?.ms ?? timeOf(map, startIndex),
      initialMode === "listen",
    );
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

  // Save the position: debounced while it changes, at once on a mode switch, on page
  // hide and on leaving.
  const pos =
    mode === "listen"
      ? { mode, index: nowIndex, ms: player.ms }
      : { mode, index, ms: timeOf(map, index) };
  const latest = useRef(pos);
  latest.current = pos;
  const save = useCallback(() => {
    const p = latest.current;
    const b = blocks[p.index];
    if (!b) return;
    client
      .savePosition(bookId, {
        blockId: b.id,
        ms: Math.round(p.ms),
        mode: p.mode,
        updatedAt: Date.now(),
      })
      .catch((e: unknown) => console.warn("couldn't save the position", e));
  }, [client, bookId, blocks]);
  const saveKey = `${pos.mode}:${pos.index}:${Math.floor(pos.ms / 10_000)}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: saveKey is the debounce trigger
  useEffect(() => {
    const t = setTimeout(save, 2000);
    return () => clearTimeout(t);
  }, [saveKey, save]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: saves on every switch
  useEffect(save, [mode]);
  useEffect(() => {
    const hide = () => document.visibilityState === "hidden" && save();
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("pagehide", save);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("pagehide", save);
      save();
    };
  }, [save]);

  const here = picked ?? index;
  const start = map ? listenStart(map, here) : null;
  const unavailable =
    book.audioMs.length === 0
      ? {
          label: "no audio",
          reason:
            book.status === "audiobookMissing"
              ? "This book has no audiobook yet."
              : "The server is still preparing the audio.",
        }
      : !map
        ? {
            label: "not synced",
            reason:
              "Processing hasn't matched the audio to the text yet. You can listen once it has.",
          }
        : !start
          ? {
              label: "not synced here",
              reason:
                "Audio sync doesn't reach this part of the book yet. It fills in as processing goes on.",
            }
          : undefined;

  const toListen = () => {
    if (!start) return;
    player.seek(start.ms, true);
    setBar(
      start.kind === "anchored"
        ? null
        : {
            dir: "listen",
            kind: start.kind,
            index: start.index,
            key: Date.now(),
          },
    );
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
      setBar(
        l.kind === "anchored"
          ? null
          : { dir: "read", kind: l.kind, index: l.index, key: Date.now() },
      );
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
    player.seek(timeOf(map, i));
    setFollowing(true);
  };

  const cur = mode === "read" ? index : nowIndex;
  const chapterTitle = blocks.find(
    (b) => b.spine === blocks[cur]?.spine && b.kind === "heading",
  )?.text;
  const span = map
    ? chapterSpan(spines, map, cur, totalMs)
    : ([0, totalMs] as [number, number]);
  const chapterLeft = minutes(
    span[1] - (mode === "read" ? timeOf(map, index) : player.ms),
  );
  const through = map
    ? (player.ms - timeOf(map, nowIndex)) /
      Math.max(
        1,
        timeOf(map, timedStep(map, nowIndex, 1)) - timeOf(map, nowIndex),
      )
    : 0;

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
      // Controls on a dark page use the dark tokens, whatever the app's theme.
      className={cn(
        "flex h-dvh flex-col bg-page text-page-ink",
        (settings.page === "dusk" || settings.page === "night") && "dark",
      )}
    >
      <audio {...player.audioProps} />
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
          <div className="truncate text-xs text-page-muted">{chapterTitle}</div>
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
          assetUrl={(href) => client.assetUrl(bookId, href)}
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
          through={Math.min(1, Math.max(0, through))}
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
              detail={`${chapterLeft} left in chapter`}
              onOpen={() => setMode("listen")}
              onParagraph={paragraph}
            />
          ) : (
            <>
              {mode === "read" ? (
                <div className="pl-3 text-xs text-page-muted tabular-nums">
                  {Math.round((100 * index) / Math.max(1, blocks.length - 1))}%
                  {map && ` · ${chapterLeft} left in chapter`}
                </div>
              ) : (
                <SpeedButton player={player} />
              )}
              <ModeSwitch
                to={mode === "read" ? "listen" : "read"}
                unavailable={mode === "read" ? unavailable : undefined}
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
    <button
      type="button"
      onClick={onClick}
      className="flex h-9 items-center gap-1.5 rounded-full bg-page-ink px-3.5 text-sm font-semibold text-page"
    >
      {children}
    </button>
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
          <div className="grid grid-cols-4 gap-2">
            {PAGES.map((p) => (
              <button
                key={p.value}
                type="button"
                data-page={p.value}
                aria-pressed={settings.page === p.value}
                onClick={() => onChange({ page: p.value })}
                className="flex h-14 flex-col items-center justify-center rounded-xl border bg-page text-page-ink aria-pressed:outline-2 aria-pressed:outline-offset-2 aria-pressed:outline-primary"
              >
                <span className="font-reading text-lg">Aa</span>
                <span className="text-xs">{p.label}</span>
              </button>
            ))}
          </div>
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
          <div className="grid grid-cols-2 gap-2">
            {(
              [
                ["paged", "Pages"],
                ["scroll", "Scrolling"],
              ] as const
            ).map(([value, label]) => (
              <Button
                key={value}
                variant={settings.layout === value ? "default" : "secondary"}
                aria-pressed={settings.layout === value}
                onClick={() => onChange({ layout: value })}
              >
                {label}
              </Button>
            ))}
          </div>
        </fieldset>
        <label className="flex items-start gap-3">
          <input
            type="checkbox"
            checked={settings.follow}
            onChange={(e) => onChange({ follow: e.target.checked })}
            className={cn("mt-0.5 size-5 accent-primary")}
          />
          <span>
            <span className="block font-medium">Keep playing while I read</span>
            <span className="block text-sm text-muted-foreground">
              Switching to Read keeps the narrator going, and the page follows
              along.
            </span>
          </span>
        </label>
      </SheetContent>
    </Sheet>
  );
}
