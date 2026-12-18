import type { Job, JobKind, Jobs, Run, RunOutcome } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { type ReactNode, useCallback, useState } from "react";
import { dateTime } from "./account";
import { type DataClient, failure } from "./client";
import { LoadFailed, type Reach } from "./load-failed";
import { minutes } from "./player";
import { useRetry } from "./retry";
import { Section } from "./section";

/** How often the page asks the server again while it's shown (`useRetry`). */
const POLL_MS = 5000;

const KINDS: Record<JobKind, string> = {
  firstPass: "First pass",
  syncAgain: "Sync again",
  updateMap: "Sync update (map)",
  updateText: "Sync update (text)",
  updateTranscript: "Sync update (audio)",
  dense: "Improving sync",
};

const OUTCOMES: Record<RunOutcome, string> = {
  ready: "Ready",
  updated: "Updated",
  failed: "Failed",
  kept: "Kept the sync it had",
};

/** The work, with its round while a pass that transcribes runs (round 0 is the first pass). */
function work(j: Job) {
  if (!j.jobs || !j.round) return KINDS[j.kind];
  return j.kind === "firstPass"
    ? `Round ${j.round}`
    : `${KINDS[j.kind]}, round ${j.round}`;
}

/** How far it is: chunks done of the run's, or a dense pass's share of the audio. */
function progress({ jobs, improving }: Job) {
  if (jobs) {
    const total = jobs.queued + jobs.leased + jobs.done + jobs.failed;
    return `${jobs.done} of ${total} chunks`;
  }
  return improving != null && `${improving}% of the audio checked`;
}

/** Why the dense pass doesn't run, if it doesn't. */
function denseNote(dense: Jobs["dense"]) {
  switch (dense.state) {
    case "off":
      return "Improving synced books is off (DENSE_PASS=false).";
    case "paused":
      return `Improving synced books waits while the server is busy: load ${dense.load?.toFixed(2)} of the limit ${dense.limit?.toFixed(2)}.`;
    case "on":
      return null;
  }
}

/**
 * What the server is working on, what waits, in the order it takes them, and the latest
 * finished runs; asked for again every few seconds while the page is shown. Read-only: each
 * book opens its book page (`onBook`).
 */
export function ServerJobs({
  client,
  onBook,
  server,
  iPhone,
}: {
  client: DataClient;
  onBook: (id: string) => void;
} & Reach) {
  const [shown, setShown] = useState<{ jobs: Jobs; at: number }>();
  const load = useCallback(
    () =>
      client.jobs().then((jobs) => setShown({ jobs, at: Date.now() / 1000 })),
    [client],
  );
  const loaded = useRetry(load, POLL_MS);

  // Signed out, what's shown can't be refreshed until sign-in: say that instead.
  if (!shown || (loaded.failed && failure(loaded.failed.error) === "signedOut"))
    return loaded.failed ? (
      <LoadFailed load={loaded} server={server} iPhone={iPhone} />
    ) : (
      <p className="text-muted-foreground">Loading…</p>
    );
  const { jobs, at } = shown;
  const title = (b: { id?: string | null; title: string }) => {
    const { id } = b;
    // A run's book may be gone from the library since.
    if (id == null)
      return <span className="text-base font-medium">{b.title}</span>;
    return (
      <Button
        variant="link"
        className="h-auto p-0 text-base font-medium text-foreground"
        onClick={() => onBook(id)}
      >
        {b.title}
      </Button>
    );
  };
  const row = (j: Job) => (
    <li key={j.id} className="p-3">
      {title(j)}
      <Line>
        {work(j)}
        {progress(j) && ` · ${progress(j)}`}
        {j.startedAt != null && ` · started ${dateTime(j.startedAt)}`}
      </Line>
    </li>
  );
  const note = denseNote(jobs.dense);
  const more = jobs.waitingTotal - jobs.waiting.length;
  return (
    <>
      {loaded.failed && (
        <p role="status" className="text-sm text-muted-foreground">
          Couldn't refresh. Showing the jobs as of {dateTime(at)}.
        </p>
      )}
      <Section id="running" title="Running now">
        <List empty="The server isn't processing anything.">
          {jobs.running.map(row)}
        </List>
      </Section>
      <Section id="waiting" title="Waiting">
        {note && <p className="text-sm text-muted-foreground">{note}</p>}
        <List empty="Nothing is waiting.">{jobs.waiting.map(row)}</List>
        {more > 0 && <Line>And {more} more.</Line>}
      </Section>
      <Section id="recent" title="Recent">
        <List empty="Nothing has finished yet.">
          {jobs.recent.map((r: Run, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: a book can finish several runs, and rows never reorder.
            <li key={i} className="p-3">
              {title(r)}
              <Line>
                {KINDS[r.kind]} · {OUTCOMES[r.outcome]}
              </Line>
              {r.error && (
                <p
                  className={`text-sm break-words ${r.outcome === "failed" ? "text-destructive" : "text-muted-foreground"}`}
                >
                  {r.error}
                </p>
              )}
              <Line>
                {dateTime(r.finishedAt)}
                {r.startedAt != null &&
                  r.finishedAt != null &&
                  ` · took ${minutes((r.finishedAt - r.startedAt) * 1000)}`}
              </Line>
            </li>
          ))}
        </List>
      </Section>
    </>
  );
}

/** Rows, or `empty` when there are none. */
function List({ empty, children }: { empty: string; children: ReactNode[] }) {
  return children.length ? (
    <ul className="divide-y rounded-md border">{children}</ul>
  ) : (
    <p className="text-sm text-muted-foreground">{empty}</p>
  );
}

const Line = ({ children }: { children: ReactNode }) => (
  <p className="text-sm text-muted-foreground">{children}</p>
);
