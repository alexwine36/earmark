import { globalMs, locate } from "./sync";
import {
  BACK_MS,
  FORWARD_MS,
  nextChapter,
  type Player,
  previousChapter,
  skip,
} from "./use-player";

export type WebPlayer = Player & {
  /** For tests: the element and the file it has loaded. */
  readonly audio: HTMLAudioElement;
  readonly file: number;
};

/**
 * A `Player` over one `<audio>` element that loads file `n` from `src(n)`, shown on the
 * system's controls through the Media Session once `nowPlaying` says what's playing.
 */
export function webPlayer(
  audioMs: number[],
  src: (n: number) => string,
): WebPlayer {
  const a = new Audio();
  a.preload = "metadata";
  let file = -1;
  // A seek waiting for its file's metadata.
  let pending: { offset: number; play: boolean } | null = null;
  let ms = 0;
  let error: string | null = null;
  const listeners = new Set<() => void>();
  const emit = () => {
    for (const l of listeners) l();
  };
  const session = globalThis.navigator?.mediaSession;
  const totalMs = audioMs.reduce((x, y) => x + y, 0);
  let chapters: number[] = [];
  // Whether this player is on the system's controls: a closed one's late events stay off.
  let shown = false;
  // The system extrapolates the position from these, so no update per tick.
  const showPosition = () => {
    if (!session || !shown || !totalMs) return;
    session.setPositionState({
      duration: totalMs / 1000,
      position: Math.min(ms, totalMs) / 1000,
      playbackRate: a.playbackRate,
    });
  };
  const setHandlers = (on: boolean) => {
    for (const [action, handler] of Object.entries(handlers)) {
      // With one chapter, the system shows its seek buttons instead.
      const track = action === "previoustrack" || action === "nexttrack";
      try {
        session?.setActionHandler(
          action as MediaSessionAction,
          on && (!track || chapters.length > 1) ? handler : null,
        );
      } catch {} // An action this browser doesn't know.
    }
  };
  const hide = () => {
    if (!session || !shown) return;
    shown = false;
    session.metadata = null;
    session.setPositionState();
    setHandlers(false);
  };
  const tryPlay = () =>
    a.play().catch((e: unknown) => {
      // A newer load or a pause interrupted it: not a failure.
      if (!(e instanceof DOMException && e.name === "AbortError")) emit();
    });

  const seek = (target: number, play?: boolean) => {
    if (audioMs.length === 0) return;
    const at = locate(audioMs, target);
    const resume = play ?? pending?.play ?? !a.paused;
    ms = globalMs(audioMs, at.file, at.offset);
    error = null;
    if (at.file !== file) {
      file = at.file;
      pending = { offset: at.offset, play: resume };
      a.src = src(at.file);
    } else if (pending) {
      pending = { offset: at.offset, play: resume };
    } else {
      a.currentTime = at.offset / 1000;
      if (resume) tryPlay();
    }
    emit();
  };

  a.addEventListener("loadedmetadata", () => {
    const p = pending;
    if (!p) return;
    pending = null;
    a.currentTime = p.offset / 1000;
    if (p.play) tryPlay();
  });
  a.addEventListener("ratechange", emit);
  for (const e of ["play", "pause", "ratechange", "seeked"])
    a.addEventListener(e, showPosition);
  a.addEventListener("timeupdate", () => {
    if (pending) return;
    ms = globalMs(audioMs, file, a.currentTime * 1000);
    emit();
  });
  a.addEventListener("play", emit);
  a.addEventListener("pause", emit);
  a.addEventListener("ended", () => {
    if (file < audioMs.length - 1) seek(globalMs(audioMs, file + 1, 0), true);
    else hide();
  });
  a.addEventListener("error", () => {
    // A src removed by release() isn't an error.
    if (!a.getAttribute("src")) return;
    pending = null;
    error = "The audio couldn't be loaded from the server.";
    emit();
  });

  const player: WebPlayer = {
    get ms() {
      return ms;
    },
    get playing() {
      // While a file loads, what will happen once it has.
      return pending ? pending.play : !a.paused;
    },
    get rate() {
      return a.playbackRate;
    },
    get error() {
      return error;
    },
    get audio() {
      return a;
    },
    get file() {
      return file;
    },
    seek,
    play() {
      if (file < 0 || pending) seek(ms, true);
      else tryPlay();
    },
    pause() {
      // A seek still loading its file mustn't start playing after this.
      if (pending) pending.play = false;
      a.pause();
      emit();
    },
    setRate(r) {
      // Kept across file loads: playbackRate survives a src change, defaultPlaybackRate too.
      a.defaultPlaybackRate = r;
      a.playbackRate = r;
    },
    nowPlaying(info) {
      if (!session) return;
      chapters = info.chapters;
      // The chapter on the artist line: Android shows title and artist only, iOS adds album.
      session.metadata = new MediaMetadata({
        title: info.title,
        artist: info.chapter ?? info.author,
        album: info.chapter ? info.author : "",
        // Sizes only rank the images: a cover's height isn't known here.
        artwork: info.artwork.map((i) => ({
          src: i.src,
          sizes: `${i.width}x${i.width}`,
        })),
      });
      shown = true;
      setHandlers(true);
      showPosition();
    },
    release() {
      hide();
      pending = null;
      a.pause();
      a.removeAttribute("src");
      a.load();
      file = -1;
    },
    subscribe(l) {
      listeners.add(l);
      return () => listeners.delete(l);
    },
  };
  const handlers: Partial<
    Record<MediaSessionAction, MediaSessionActionHandler>
  > = {
    play: () => player.play(),
    pause: () => player.pause(),
    seekbackward: (d) =>
      skip(player, d.seekOffset != null ? -d.seekOffset * 1000 : -BACK_MS),
    seekforward: (d) =>
      skip(player, d.seekOffset != null ? d.seekOffset * 1000 : FORWARD_MS),
    seekto: (d) => d.seekTime != null && seek(d.seekTime * 1000),
    previoustrack: () => {
      const to = previousChapter(chapters, ms);
      if (to !== undefined) seek(to);
    },
    nexttrack: () => {
      const to = nextChapter(chapters, ms);
      if (to !== undefined) seek(to);
    },
  };
  return player;
}
