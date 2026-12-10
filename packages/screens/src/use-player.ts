import { useCallback, useRef, useState } from "react";
import { globalMs, locate } from "./sync";

/**
 * Plays a book's audio files as one timeline with a single `<audio>` element: spread
 * `audioProps` onto it. Times are global ms across all files.
 */
export function usePlayer(audioMs: number[], src: (n: number) => string) {
  const ref = useRef<HTMLAudioElement>(null);
  const file = useRef(-1);
  // A seek waiting for the new file's metadata.
  const pending = useRef<{ offset: number; play: boolean } | null>(null);
  const [ms, setMs] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [rate, setRateState] = useState(1);

  const seek = useCallback(
    (target: number, play?: boolean) => {
      const a = ref.current;
      if (!a || audioMs.length === 0) return;
      const at = locate(audioMs, target);
      const resume = play ?? !a.paused;
      setMs(globalMs(audioMs, at.file, at.offset));
      if (at.file !== file.current) {
        file.current = at.file;
        pending.current = { offset: at.offset, play: resume };
        a.src = src(at.file);
        return;
      }
      if (pending.current) {
        pending.current = { offset: at.offset, play: resume };
        return;
      }
      a.currentTime = at.offset / 1000;
      if (resume) a.play().catch(() => setPlaying(false));
    },
    [audioMs, src],
  );

  const play = useCallback(() => {
    const a = ref.current;
    if (!a) return;
    if (file.current < 0) seek(ms, true);
    else a.play().catch(() => setPlaying(false));
  }, [ms, seek]);

  const pause = useCallback(() => {
    // A seek still loading its file mustn't start playing after this.
    if (pending.current) pending.current.play = false;
    ref.current?.pause();
  }, []);

  const setRate = useCallback((r: number) => {
    setRateState(r);
    if (ref.current) ref.current.playbackRate = r;
  }, []);

  const audioProps = {
    ref,
    preload: "metadata",
    onLoadedMetadata: () => {
      const a = ref.current;
      const p = pending.current;
      if (!a || !p) return;
      pending.current = null;
      a.playbackRate = rate;
      a.currentTime = p.offset / 1000;
      if (p.play) a.play().catch(() => setPlaying(false));
    },
    onTimeUpdate: () => {
      const a = ref.current;
      if (a && !pending.current)
        setMs(globalMs(audioMs, file.current, a.currentTime * 1000));
    },
    onPlay: () => setPlaying(true),
    onPause: () => setPlaying(false),
    onEnded: () => {
      if (file.current < audioMs.length - 1)
        seek(globalMs(audioMs, file.current + 1, 0), true);
    },
  } as const;

  return { audioProps, ms, playing, rate, seek, play, pause, setRate };
}

export type Player = ReturnType<typeof usePlayer>;
