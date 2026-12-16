import { useSyncExternalStore } from "react";

/** What's playing, for the system's controls: the lock screen, a headset, media keys. */
type NowPlaying = {
  title: string;
  author: string;
  chapter?: string;
  /** The cover at each size the server makes, with its width; none without a cover. */
  artwork: { src: string; width: number }[];
  /** Each chapter's start in ms, rising: previous and next chapter. */
  chapters: number[];
};

/**
 * Plays a book's audio files as one timeline; times are global ms across all files. Web:
 * `webPlayer` (an `<audio>` element); mobile swaps in a native player.
 */
export interface Player {
  /** Changes at playback rate: read it with `usePlayerState` only where it's shown. */
  readonly ms: number;
  readonly playing: boolean;
  readonly rate: number;
  /** Why the audio can't play, until the next seek. */
  readonly error: string | null;
  seek(ms: number, play?: boolean): void;
  play(): void;
  pause(): void;
  setRate(rate: number): void;
  /** Shows what's playing on the system's controls, and lets them control the player. */
  nowPlaying(info: NowPlaying): void;
  /**
   * Stops and lets go of the audio, and clears the system's controls; a later seek or play
   * picks the audio up again.
   */
  release(): void;
  subscribe(listener: () => void): () => void;
}

/** A value derived from the player; the component re-renders only when it changes. */
export function usePlayerState<T extends string | number | boolean | null>(
  player: Player,
  select: (p: Player) => T,
): T {
  return useSyncExternalStore(player.subscribe, () => select(player));
}

/** The skip buttons' steps back and forward, in ms. */
export const BACK_MS = 15_000;
export const FORWARD_MS = 30_000;

/** Skips `by` ms (back when negative), not before the start. */
export const skip = (player: Player, by: number) =>
  player.seek(Math.max(0, player.ms + by));

/** Previous chapter within this long of a chapter's start goes to the one before. */
const RESTART_MS = 3000;

/**
 * Where previous chapter goes from `ms`: this chapter's start, early in it the one before's;
 * none before the first.
 */
export const previousChapter = (chapters: number[], ms: number) =>
  chapters.filter((c) => c <= ms - RESTART_MS).at(-1);

/** Where next chapter goes from `ms`; none in the last chapter. */
export const nextChapter = (chapters: number[], ms: number) =>
  chapters.find((c) => c > ms);
