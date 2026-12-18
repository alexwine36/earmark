import type { Bookmark, Mode, State } from "@repo/bindings";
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
import { ArrowLeft } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  pageColor,
  type Settings,
  usePositionSaver,
  useSettings,
} from "./book-hooks";
import {
  afterSave,
  atEnd,
  chapterKeys,
  chapterPictures,
  charStarts,
  type Finishing,
  narratedEnd,
  pictureAt,
  pictureName,
  savedMs,
  sentenceNow,
  sentences,
  spineRanges,
  startIndex,
  toc,
  tocAt,
  unavailable,
} from "./book-state";
import {
  BookmarkButton,
  bookmarkAt,
  bookmarkNear,
  useBookmarks,
} from "./bookmarks";
import { audioChapterAt, audioChapterSpan, placeOf } from "./chapters";
import {
  type ContentBlock,
  cover,
  coverSizes,
  type DataClient,
  type LoadedBook,
  loadBook,
} from "./client";
import { formats } from "./library-state";
import {
  leftMs,
  MiniPlayer,
  minutes,
  PlayerView,
  useResumeRewind,
  useSleep,
} from "./player";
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

/** A block's text for the player's column; none for a picture (its alt text isn't prose). */
const prose = (b: ContentBlock | undefined) =>
  b?.kind === "image" ? "" : (b?.text ?? "");

export { DEFAULT_SETTINGS, SETTINGS_KEY } from "./book-hooks";

import { LoadFailed, type Reach } from "./load-failed";
import { useRetry } from "./retry";

/** Makes the player for a book's audio files (`audioMs`: each file's duration). */
export type CreatePlayer = (bookId: string, audioMs: number[]) => Player;

type BookScreenProps = {
  client: DataClient;
  createPlayer: CreatePlayer;
  bookId: string;
  /** The mode to open in; the position decides where, unless `block` or `ms` does. */
  mode?: Mode;
  /** The block to open at instead: a chapter's start. */
  block?: string;
  /** The audio time to open at instead, in Listen: an audiobook chapter's start. */
  ms?: number;
  /** Called once the book has opened at `block` or `ms`, which then mustn't be passed again. */
  onOpened?: () => void;
  onBack: () => void;
} & Reach;

/** One book, read or listened to: the reader, the player and the switch between them. */
export function BookScreen({
  client,
  createPlayer,
  bookId,
  mode,
  block,
  ms,
  onOpened,
  onBack,
  server,
  iPhone,
}: BookScreenProps) {
  const [data, setData] = useState<LoadedBook | "unreadable">();
  const opened = useRetry(
    useCallback(
      () =>
        loadBook(client, bookId).then((d) =>
          // Without text (none, or the EPUB failed), the audio alone still opens.
          setData(d.blocks.length || d.book.audioMs.length ? d : "unreadable"),
        ),
      [client, bookId],
    ),
  );

  const back = (
    <Button variant="secondary" onClick={onBack}>
      <ArrowLeft />
      Library
    </Button>
  );
  if (data === "unreadable")
    return (
      <div className="mx-auto max-w-xl p-5">
        <p role="alert" className="text-destructive">
          Couldn't open this book: the server couldn't read this book
        </p>
        <div className="mt-4">{back}</div>
      </div>
    );
  if (opened.failed)
    return (
      <div className="mx-auto max-w-xl p-5">
        <LoadFailed
          error={opened.failed.error}
          server={server}
          iPhone={iPhone}
          trying={opened.trying}
          onRetry={opened.retry}
        >
          {back}
        </LoadFailed>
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
      // Without text, there's only listening.
      initialMode={data.blocks.length ? (mode ?? "read") : "listen"}
      block={block}
      ms={ms}
      onOpened={onOpened}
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
  block,
  ms,
  onOpened,
  onBack,
}: {
  client: DataClient;
  createPlayer: CreatePlayer;
  bookId: string;
  data: LoadedBook;
  initialMode: Mode;
  block?: string;
  ms?: number;
  onOpened?: () => void;
  onBack: () => void;
}) {
  const { book, blocks, map, position } = data;
  const bookmarks = useBookmarks(client, bookId, data.bookmarks);
  const [settings, setSettings] = useSettings();
  const [settingsOpen, setSettingsOpen] = useState(false);

  const [player] = useState(() => createPlayer(bookId, book.audioMs));
  useEffect(() => () => player.release(), [player]);
  const rate = usePlayerState(player, (p) => p.rate);
  const totalMs = book.audioMs.reduce((a, b) => a + b, 0);
  const hasText = blocks.length > 0;
  const list = useMemo(() => toc(blocks), [blocks]);
  const keys = useMemo(() => chapterKeys(blocks, list), [blocks, list]);
  const ranges = useMemo(() => spineRanges(blocks), [blocks]);
  const starts = useMemo(() => charStarts(blocks), [blocks]);
  const assetUrl = useCallback(
    (href: string) => client.assetUrl(bookId, href),
    [client, bookId],
  );
  const search = useCallback(
    (q: string) => client.search(bookId, q),
    [client, bookId],
  );

  const end = useMemo(() => narratedEnd(blocks, list), [blocks, list]);
  // A finished book whose place is its end opens at its start; one marked finished short of
  // it, at its place (ux.md, Finished).
  const [again] = useState(
    () =>
      book.finishedAt != null &&
      (!position ||
        atEnd(
          end,
          startIndex(blocks, position.blockId),
          position.mode,
          position.ms,
          totalMs,
        )),
  );
  const resume = again ? null : position;
  const [first] = useState(() => startIndex(blocks, block, resume?.blockId));
  const [mode, setMode] = useState(initialMode);
  const [index, setIndex] = useState(first);
  // Why Listen can't start here, said in the notice row after a tap, until the page moves on.
  const [why, setWhy] = useState<{ at: number; reason: string }>();
  const [target, setTarget] = useState({ index: first });
  const [wash, setWash] = useState<Wash | null>(null);
  const [bar, setBar] = useState<Bar | null>(null);
  const [following, setFollowing] = useState(true);

  // Re-renders on a block change only, not on every playback tick.
  const nowIndex = usePlayerState(player, (p) =>
    map ? Math.max(0, blockAt(map, p.ms)) : index,
  );
  // Set by a switch to Read while playing: the mini player stays up through a pause.
  const [along, setAlong] = useState(false);
  const followAlong = mode === "read" && settings.follow && along;

  const listenFrom = (start: { ms: number; kind: State; index: number }) => {
    player.seek(start.ms, true);
    setBar(barFor("listen", start));
  };

  // Restore the audio position once. Opening in Listen from a place read last goes
  // through the switch (lead-in, early start, bar); from a place listened to, it resumes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: on open only
  useEffect(() => {
    if (block !== undefined || ms !== undefined) onOpened?.();
    if (book.audioMs.length) restoreAudio();
    if (finish.current.finished) finish.current.from = savedPlace();
  }, []);

  const restoreAudio = () => {
    // The speed this reader last listened to this book at.
    if (book.rate) player.setRate(book.rate);
    const start = map && listenStart(map, first);
    // A chapter opened in Read: the audio goes there too, if the map says where.
    const chapterMs =
      blocks[first]?.id === block && map ? timeOf(map, first) : undefined;
    if (ms !== undefined && initialMode === "listen") player.seek(ms, true);
    else if (initialMode === "listen" && resume?.mode !== "listen" && start)
      listenFrom(start);
    else
      player.seek(
        chapterMs ?? resume?.ms ?? timeOf(map, first),
        initialMode === "listen",
      );
  };

  // Follow-along: the page follows the narrator until the reader turns it by hand.
  useEffect(() => {
    if (followAlong && following) setTarget({ index: nowIndex });
  }, [followAlong, following, nowIndex]);

  const at = mode === "listen" ? nowIndex : index;
  // The audiobook's own chapter, which times the chapter until there's a map; and for an
  // audiobook alone, a tick every 10 s to save the position by.
  const chapters = book.audioChapters;
  const audioAt = usePlayerState(player, (p) => audioChapterAt(chapters, p.ms));
  const tick = usePlayerState(player, (p) =>
    hasText ? 0 : Math.floor(p.ms / 10_000),
  );
  // A pause is saved at once, so a reload or another device rewinds by it.
  const pausedAt = useResumeRewind(player, map, position);
  const playing = usePlayerState(player, (p) => p.playing);
  const finish = useRef<Finishing>({ finished: book.finishedAt != null });
  // Whether the server has the book finished; a mark that fails is sent again by the next save.
  const marked = useRef(finish.current.finished);
  /** The place to save: the block ("" without text) and the audio time. */
  const savedPlace = () => ({
    blockId: blocks[at]?.id ?? "",
    ms: Math.round(savedMs(mode, map, at, player.ms, resume)),
  });
  usePositionSaver(
    client,
    bookId,
    () => {
      // The book has text but no block is here (the EPUB failed): saving would wipe the
      // reading position.
      if (formats(book).ebook && !blocks[at]) return null;
      const { blockId, ms } = savedPlace();
      finish.current = afterSave(
        finish.current,
        { blockId, ms },
        atEnd(end, at, mode, ms, totalMs),
      );
      const want = finish.current.finished;
      if (want !== marked.current)
        // Reading on from a place short of the end cancels the finish; reading a book
        // again from its start doesn't.
        client.setFinished(bookId, want, !want && again).then(
          () => {
            marked.current = want;
          },
          (e: unknown) => console.warn("couldn't mark the book", e),
        );
      // A finished book keeps its place until the reader moves off where it opened.
      if (finish.current.from) return null;
      return {
        blockId,
        ms,
        mode,
        updatedAt: Date.now(),
        place: placeOf(blocks, map, chapters, at, ms, totalMs),
        // A book without audio has no speed: the stored one stays.
        rate: book.audioMs.length ? rate : undefined,
        pausedAt: pausedAt(),
      };
    },
    `${mode}:${at}:${tick}:${rate}:${playing}`,
    mode,
  );

  const start = map ? listenStart(map, index) : null;

  // The place to bookmark: the block, with the playhead while listening. Listening without a
  // map (or without text), the block isn't where the audio is: the playhead alone decides.
  const byTime = mode === "listen" && !map;
  const find = (l: Bookmark[], ms: number) =>
    byTime ? bookmarkNear(l, ms) : bookmarkAt(l, blocks, map, at);
  const here = () => ({
    blockId: byTime ? "" : (blocks[at]?.id ?? ""),
    ms: mode === "listen" ? Math.round(player.ms) : null,
  });
  // By time, re-renders when the bookmark here changes, not on every playback tick.
  const near = usePlayerState(player, (p) =>
    byTime ? (bookmarkNear(bookmarks.list, p.ms)?.id ?? null) : null,
  );
  const bookmark = (
    <BookmarkButton
      on={byTime ? near != null : !!bookmarkAt(bookmarks.list, blocks, map, at)}
      onToggle={() => {
        const ms = player.ms;
        bookmarks.toggle(here(), (l) => find(l, ms));
      }}
    />
  );

  const toListen = () => {
    if (!start) return;
    listenFrom(start);
    setWash(null);
    setMode("listen");
  };

  const toRead = () => {
    // Decision 1: switching to Read pauses, unless follow-along is on.
    if (!settings.follow) player.pause();
    setAlong(player.playing);
    const l = map && readLanding(map, player.ms);
    if (l) {
      setTarget({ index: l.index });
      setWash(l);
      setBar(barFor("read", l));
    }
    setFollowing(true);
    setMode("read");
  };

  /** Opens the reader at block `i` with the landing wash on it. */
  const landAt = (i: number) => {
    setTarget({ index: i });
    setWash({ kind: "anchored", index: i, lo: i, hi: i });
  };

  // ‹ Earlier / Later ›: one block each way.
  const nudge = (step: 1 | -1) => {
    if (!bar || !map) return;
    const i = timedStep(map, bar.index, step);
    if (bar.dir === "listen")
      player.seek(Math.max(0, timeOf(map, i) - LEAD_MS));
    else landAt(i);
    setBar({ ...bar, index: i, key: Date.now() });
  };
  const hideBar = useCallback(() => setBar(null), []);

  const onManual = useCallback(() => {
    setWash(null);
    setFollowing(false);
  }, []);

  /** ‹¶ or ¶›: the next synced paragraph that way, if there is one. */
  const paragraph = (step: 1 | -1) => {
    const i = map ? timedStep(map, nowIndex, step) : nowIndex;
    if (!map || i === nowIndex) return undefined;
    return () => {
      player.seek(Math.max(0, timeOf(map, i) - LEAD_MS));
      setFollowing(true);
    };
  };

  const spanOf = (i: number): [number, number] =>
    map
      ? chapterSpan(keys, map, i, totalMs)
      : audioChapterSpan(chapters, audioAt, totalMs);
  // The narrator's chapter: the player's, the mini player's and the sleep timer's.
  const span = spanOf(nowIndex);
  const sleep = useSleep(player, map || chapters.length ? span[1] : undefined);
  // Each chapter's start, rising, timed as `spanOf` times them: previous and next chapter.
  const chapterStarts = useMemo(
    () =>
      map
        ? // Its first timed block's (`chapterSpan`'s start); none for one not timed yet.
          [
            ...keys
              .reduce((starts, k, j) => {
                const t = map.blocks[j]?.startMs;
                if (t != null && !starts.has(k)) starts.set(k, t);
                return starts;
              }, new Map<number, number>())
              .values(),
          ]
        : chapters.map((c) => c.startMs),
    [map, keys, chapters],
  );
  // Past the last synced block, where the narrator is isn't known: no sentence then.
  const lost = map?.blocks[nowIndex + 1]?.state === "unresolved";
  // Before the player's early return (hooks); none while reading, so reading doesn't segment.
  const listening = mode === "listen" && !lost;
  // The narrator's paragraph, between the ones around it: the player's read-along column.
  const column = useMemo(
    () =>
      listening
        ? {
            before: prose(blocks[nowIndex - 1]),
            sentences: sentences(prose(blocks[nowIndex])),
            after: prose(blocks[nowIndex + 1]),
          }
        : { before: "", sentences: [], after: "" },
    [blocks, nowIndex, listening],
  );
  // The narrator's chapter's pictures, and which it's at.
  const chapterKey = keys[nowIndex];
  const pictureBlocks = useMemo(
    () => chapterPictures(blocks, keys, chapterKey),
    [blocks, keys, chapterKey],
  );
  const pictureList = useMemo(
    () =>
      pictureBlocks.map((k, n) => {
        const b = blocks[k];
        return {
          src: b?.kind === "image" ? assetUrl(b.href) : "",
          name: pictureName(blocks, k) ?? `Picture ${n + 1}`,
        };
      }),
    [pictureBlocks, blocks, assetUrl],
  );
  const { last, on } = pictureAt(blocks, keys, pictureBlocks, nowIndex, map);
  const pictures = { list: pictureList, last, on: on && listening };
  const sentence = usePlayerState(player, (p) =>
    listening ? sentenceNow(map, nowIndex, column.sentences, p.ms) : -1,
  );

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

  // How far the narrator is through the book, 0–100: the player's and the mini player's bar.
  const listened = hasText
    ? (100 * (starts[nowIndex] ?? 0)) / (starts.at(-1) || 1)
    : (100 * tick * 10_000) / (totalMs || 1);
  const coverArt = {
    title: book.title,
    author: book.author,
    tint: book.tint,
    chapter: hasText ? tocAt(list, nowIndex)?.title : chapters[audioAt]?.title,
  };
  // The picture the narrator is at takes the cover's place there too.
  const picture = pictures.on ? pictures.list[pictures.last]?.src : undefined;
  // On the lock screen: changes with the chapter or the picture, not on every tick.
  useEffect(() => {
    if (!book.audioMs.length) return;
    player.nowPlaying({
      title: book.title,
      author: book.author,
      chapter: coverArt.chapter,
      // Its size isn't known; sizes only rank images, and this is the only one.
      artwork: picture
        ? [{ src: picture, width: 512 }]
        : coverSizes(client, book),
      chapters: chapterStarts,
    });
  }, [player, client, book, coverArt.chapter, chapterStarts, picture]);

  // The mini player: while reading along, and under a full-screen picture.
  const mini = (onOpen: () => void) => (
    <MiniPlayer
      player={player}
      {...coverArt}
      cover={cover(client, book, "grid")}
      chapterEnd={span[1]}
      progress={listened}
      onOpen={onOpen}
      onPrev={paragraph(-1)}
      onNext={paragraph(1)}
    />
  );

  const settingsSheet = (
    <ReaderSettings
      open={settingsOpen}
      onOpenChange={setSettingsOpen}
      settings={settings}
      onChange={setSettings}
    />
  );

  if (mode === "listen")
    return (
      <>
        <PlayerView
          player={player}
          {...coverArt}
          cover={cover(client, book, "player")}
          now={{ ...column, at: sentence }}
          span={span}
          progress={listened}
          fontSize={settings.fontSize}
          sleep={sleep}
          onBack={onBack}
          onRead={hasText ? toRead : undefined}
          onSettings={() => setSettingsOpen(true)}
          bookmark={bookmark}
          pictures={pictures}
          mini={mini}
          notice={
            barEl ??
            (formats(book).ebook && !hasText && (
              <p role="status" className="text-sm text-muted-foreground">
                The ebook couldn't be opened.
              </p>
            ))
          }
        />
        {settingsSheet}
      </>
    );

  const cant = unavailable(book, blocks, map, index);
  // Gone once the position moves, so turning back doesn't bring it back.
  if (why && why.at !== index) setWhy(undefined);
  const said = why?.at === index && (
    <p
      role="status"
      className="rounded-full bg-page-ink px-3.5 py-2 text-sm text-page shadow-pill"
    >
      {why.reason}
    </p>
  );

  return (
    <div
      data-page={pageColor(settings)}
      className="fullscreen-safe flex flex-col bg-page text-page-ink"
    >
      <Reader
        blocks={blocks}
        end={end}
        ranges={ranges}
        assetUrl={assetUrl}
        layout={settings.layout}
        fontSize={settings.fontSize}
        target={target}
        onIndex={setIndex}
        index={index}
        onManual={onManual}
        search={search}
        onFound={(i) => {
          onManual();
          landAt(i);
        }}
        wash={wash}
        narrator={followAlong ? nowIndex : undefined}
        title={book.title}
        onBack={onBack}
        onSettings={() => setSettingsOpen(true)}
        bookmark={bookmark}
        left={
          map
            ? `${minutes(leftMs(spanOf(index)[1], timeOf(map, index), rate))} left in chapter`
            : undefined
        }
        listen={
          <ModeSwitch
            to="listen"
            label="Listen from here"
            unavailable={cant?.label}
            onSwitch={
              cant ? () => setWhy({ at: index, reason: cant.reason }) : toListen
            }
          />
        }
        notice={
          (barEl || said) && (
            <>
              {barEl}
              {said}
            </>
          )
        }
        playFrom={
          followAlong && map
            ? (i) => {
                const s = listenStart(map, i);
                return (
                  s &&
                  (() => {
                    listenFrom(s);
                    setFollowing(true);
                  })
                );
              }
            : undefined
        }
        onBackToNarrator={
          followAlong && !following
            ? () => {
                setFollowing(true);
                setTarget({ index: nowIndex });
              }
            : undefined
        }
        bar={followAlong && mini(() => setMode("listen"))}
      />
      {settingsSheet}
    </div>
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
            value={pageColor(settings)}
            onValueChange={(v) =>
              v && onChange({ page: v as Settings["page"], pagePicked: true })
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
