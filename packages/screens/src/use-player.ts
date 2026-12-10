import { useSyncExternalStore } from "react";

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
  /** Stops and lets go of the audio; a later seek or play picks it up again. */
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
