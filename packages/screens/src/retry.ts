import { useEffect, useState } from "react";
import { failure } from "./client";

/** Why the last try failed, and which try it was (0: the first), for the backoff. */
export type Failed = { error: unknown; tries: number };

/**
 * Tries again on its own: after 2, 4, 8… seconds (at most a minute), and at once when the
 * app comes back to the front or the network comes back. Signed out is for sign-in to fix.
 * Returns what stops it.
 */
export function retryLater(failed: Failed, again: () => void) {
  if (failure(failed.error) === "signedOut") return;
  // Hidden, it waits: coming back to the front tries at once.
  const timer = setTimeout(
    () => !document.hidden && again(),
    Math.min(2000 * 2 ** failed.tries, 60_000),
  );
  const shown = () => document.visibilityState === "visible" && again();
  window.addEventListener("online", again);
  document.addEventListener("visibilitychange", shown);
  return () => {
    clearTimeout(timer);
    window.removeEventListener("online", again);
    document.removeEventListener("visibilitychange", shown);
  };
}

/**
 * Runs `load` (a stable function: `useCallback`, which keeps what it loads) and, while it
 * fails, tries again (`retryLater`). `failed` says why the last try failed, `trying` that
 * another is on its way, and `retry` tries at once.
 */
export function useRetry(load: () => Promise<unknown>) {
  const [failed, setFailed] = useState<Failed>();
  const [tries, setTries] = useState(0);
  useEffect(() => {
    let live = true;
    load().then(
      () => live && setFailed(undefined),
      (error: unknown) => live && setFailed({ error, tries }),
    );
    return () => {
      live = false;
    };
  }, [load, tries]);
  useEffect(
    () => failed && retryLater(failed, () => setTries(failed.tries + 1)),
    [failed],
  );
  return {
    failed,
    trying: !!failed && tries > failed.tries,
    retry: () => failed && setTries(failed.tries + 1),
  };
}
