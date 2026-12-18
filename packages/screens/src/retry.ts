import { useEffect, useRef, useState } from "react";
import { failure } from "./client";

/** Why the last try failed, and which try it was (0: the first), for the backoff. */
type Failed = { error: unknown; tries: number };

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
 * fails, tries again (`retryLater`); with `every` (ms), runs it again that often while it
 * doesn't fail and the page is shown. `failed` says why the last try failed, `trying` that
 * another is on its way, and `retry` tries at once.
 */
export function useRetry(load: () => Promise<unknown>, every?: number) {
  const [failed, setFailed] = useState<Failed>();
  const [tries, setTries] = useState(0);
  const [polls, setPolls] = useState(0);
  // The tries before the last success: a failure after it backs off from the start.
  const ok = useRef(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `polls` asks for another run.
  useEffect(() => {
    let live = true;
    load().then(
      () => {
        if (!live) return;
        ok.current = tries;
        setFailed(undefined);
      },
      (error: unknown) =>
        live && setFailed({ error, tries: tries - ok.current }),
    );
    return () => {
      live = false;
    };
  }, [load, tries, polls]);
  useEffect(
    () => failed && retryLater(failed, () => setTries((t) => t + 1)),
    [failed],
  );
  useEffect(() => {
    if (!every || failed) return;
    const timer = setInterval(
      () => !document.hidden && setPolls((p) => p + 1),
      every,
    );
    return () => clearInterval(timer);
  }, [every, failed]);
  return {
    failed,
    trying: !!failed && tries - ok.current > failed.tries,
    retry: () => failed && setTries((t) => t + 1),
  };
}
