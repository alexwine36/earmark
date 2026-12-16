import { beforeEach, expect, test } from "bun:test";
import { webPlayer } from "./web-player";

// Just enough of <audio> for the player: it loads when told, plays and pauses.
class FakeAudio extends EventTarget {
  paused = true;
  currentTime = 0;
  playbackRate = 1;
  defaultPlaybackRate = 1;
  preload = "";
  private srcAttr: string | null = null;
  set src(v: string) {
    this.srcAttr = v;
  }
  getAttribute() {
    return this.srcAttr;
  }
  removeAttribute() {
    this.srcAttr = null;
  }
  load() {}
  play() {
    this.paused = false;
    this.dispatchEvent(new Event("play"));
    return Promise.resolve();
  }
  pause() {
    this.paused = true;
    this.dispatchEvent(new Event("pause"));
  }
}
globalThis.Audio = FakeAudio as unknown as typeof Audio;
globalThis.MediaMetadata = class {
  constructor(init: MediaMetadataInit) {
    Object.assign(this, init);
  }
} as unknown as typeof MediaMetadata;

const session = {
  metadata: null as MediaMetadataInit | null,
  handlers: new Map<string, MediaSessionActionHandler>(),
  positions: [] as (MediaPositionState | undefined)[],
  setActionHandler(action: string, h: MediaSessionActionHandler | null) {
    if (h) this.handlers.set(action, h);
    else this.handlers.delete(action);
  },
  setPositionState(s?: MediaPositionState) {
    this.positions.push(s);
  },
};
Object.defineProperty(globalThis.navigator, "mediaSession", {
  value: session,
});

const MIN = 60_000;
const info = {
  title: "The Wind in the Willows",
  author: "Kenneth Grahame",
  chapter: "II. The Open Road",
  artwork: [
    { src: "/c/grid", width: 320 },
    { src: "/c/player", width: 1000 },
  ],
  chapters: [0, 10 * MIN, 20 * MIN],
};

/** A player of one 30-minute file, loaded at `ms` and shown on the system's controls. */
function shown(ms: number, chapters = info.chapters) {
  const p = webPlayer([30 * MIN], () => "/a/0");
  p.seek(ms);
  p.audio.dispatchEvent(new Event("loadedmetadata"));
  p.nowPlaying({ ...info, chapters });
  return p;
}
const act = (action: MediaSessionAction, d: object = {}) =>
  session.handlers.get(action)?.({ action, ...d });

beforeEach(() => {
  session.metadata = null;
  session.handlers.clear();
  session.positions = [];
});

test("the lock screen shows the book, its chapter and its cover, and the position", () => {
  shown(12 * MIN);
  expect(session.metadata).toEqual({
    title: "The Wind in the Willows",
    artist: "II. The Open Road",
    album: "Kenneth Grahame",
    artwork: [
      { src: "/c/grid", sizes: "320x320" },
      { src: "/c/player", sizes: "1000x1000" },
    ],
  });
  expect(session.positions.at(-1)).toEqual({
    duration: 1800,
    position: 720,
    playbackRate: 1,
  });
  expect([...session.handlers.keys()].sort()).toEqual([
    "nexttrack",
    "pause",
    "play",
    "previoustrack",
    "seekbackward",
    "seekforward",
    "seekto",
  ]);
});

test("without a chapter, the author is the artist", () => {
  const p = webPlayer([MIN], () => "/a/0");
  p.nowPlaying({ ...info, chapter: undefined });
  expect(session.metadata).toMatchObject({ artist: "Kenneth Grahame" });
});

test("the position is kept current on a play, pause or speed change, not on a time tick", () => {
  const p = shown(12 * MIN);
  const before = session.positions.length;
  p.audio.currentTime = 12 * 60 + 5;
  p.audio.dispatchEvent(new Event("timeupdate"));
  expect(session.positions.length).toBe(before);
  p.setRate(1.5);
  p.audio.dispatchEvent(new Event("ratechange"));
  expect(session.positions.at(-1)).toEqual({
    duration: 1800,
    position: 725,
    playbackRate: 1.5,
  });
});

test("previous and next go by chapter; previous early in one goes to the one before", () => {
  const p = shown(15 * MIN);
  act("nexttrack");
  expect(p.ms).toBe(20 * MIN);
  act("nexttrack"); // The last chapter: nowhere to go.
  expect(p.ms).toBe(20 * MIN);
  act("previoustrack"); // At its start: the one before.
  expect(p.ms).toBe(10 * MIN);
  p.seek(10 * MIN + 5000);
  act("previoustrack"); // Into it: its start.
  expect(p.ms).toBe(10 * MIN);
});

test("before the first chapter, previous stays put", () => {
  const p = shown(2 * MIN, [5 * MIN, 10 * MIN]);
  act("previoustrack");
  expect(p.ms).toBe(2 * MIN);
});

test("with one chapter or none, there's no previous or next: the seek buttons show instead", () => {
  for (const chapters of [[], [0]]) {
    session.handlers.clear();
    shown(6 * 60 * MIN, chapters);
    expect(session.handlers.has("previoustrack")).toBe(false);
    expect(session.handlers.has("nexttrack")).toBe(false);
    expect(session.handlers.has("seekbackward")).toBe(true);
  }
});

test("headset and media keys play, pause, skip by the player's steps, and seek", () => {
  const p = shown(15 * MIN);
  act("play");
  expect(p.playing).toBe(true);
  act("pause");
  expect(p.playing).toBe(false);
  act("seekbackward");
  expect(p.ms).toBe(15 * MIN - 15_000);
  act("seekforward");
  expect(p.ms).toBe(15 * MIN + 15_000);
  act("seekbackward", { seekOffset: 10 });
  expect(p.ms).toBe(15 * MIN + 5000);
  act("seekto", { seekTime: 60 });
  expect(p.ms).toBe(MIN);
});

test("closing the player clears the system's controls, and its late events stay off them", () => {
  const p = shown(0);
  p.release();
  expect(session.metadata).toBeNull();
  expect(session.handlers.size).toBe(0);
  expect(session.positions.at(-1)).toBeUndefined();
  // The next book is shown; the closed player's pause arrives after.
  shown(MIN);
  const next = session.positions.at(-1);
  p.audio.dispatchEvent(new Event("pause"));
  expect(session.positions.at(-1)).toBe(next);
});

test("the end of the book clears the system's controls", () => {
  const p = shown(29 * MIN);
  p.audio.dispatchEvent(new Event("ended"));
  expect(session.metadata).toBeNull();
  expect(session.handlers.size).toBe(0);
});
