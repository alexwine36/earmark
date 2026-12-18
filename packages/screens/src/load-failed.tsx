import { Button } from "@repo/ui/components/button";
import { StatusLine } from "@repo/ui/components/status-line";
import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";
import { errorMessage } from "./account";
import { type Failure, failure } from "./client";
import type { useRetry } from "./retry";

/** Something went wrong: what, in a line, what to do (`hint`), and what can be done here. */
export function Alert({
  title,
  hint,
  children,
}: {
  title: string;
  hint: string;
  children?: ReactNode;
}) {
  return (
    <div role="alert" className="rounded-lg border bg-muted p-3.5">
      <StatusLine dot="bg-destructive" className="font-medium text-foreground">
        {title}
      </StatusLine>
      <p className="mt-1 text-sm text-muted-foreground">{hint}</p>
      {children}
    </div>
  );
}

/** Where the server is, for what a failure to reach it says. */
export type Reach = {
  /** The server's name (its host), to say which one can't be reached. */
  server?: string;
  /** In the iPhone app, where a denied Local Network permission looks like an unreachable
   * server and no retry fixes it. */
  iPhone?: boolean;
};

/** What each failure says, and what the reader can do about it. */
const FAILED: Record<Failure, { title: string; hint: string }> = {
  unreachable: {
    title: "Can't reach the server",
    hint: "Check that you're on the same network or VPN as the server, and that it's running. Earmark keeps trying. In Settings you can check the server's address.",
  },
  signedOut: {
    title: "You're signed out",
    hint: "Sign in again.",
  },
  server: {
    title: "The server ran into a problem",
    hint: "Earmark keeps trying. If it doesn't pass, an admin can check the server's log.",
  },
};

/**
 * A screen couldn't load (`useRetry`): why, in plain words, what to do, and the error itself.
 * `children` are the screen's own buttons, beside Try again.
 */
export function LoadFailed({
  load: { failed, trying, retry },
  server,
  iPhone,
  children,
}: Reach & {
  load: ReturnType<typeof useRetry>;
  children?: ReactNode;
}) {
  const error = failed?.error;
  const kind = failure(error);
  const { title, hint } = FAILED[kind];
  return (
    <Alert
      title={kind === "unreachable" && server ? `Can't reach ${server}` : title}
      hint={
        kind === "unreachable" && iPhone
          ? `${hint} If the server is on your home network, allow Earmark in the iPhone's Settings › Privacy & Security › Local Network.`
          : hint
      }
    >
      <div className="mt-3 flex gap-2">
        {kind !== "signedOut" && (
          <Button onClick={retry} disabled={trying}>
            {trying ? "Trying again…" : "Try again"}
          </Button>
        )}
        {children}
      </div>
      {/* The book page's Chapters fold, smaller. */}
      <details className="group mt-3">
        <summary className="inline-flex cursor-pointer list-none items-center gap-1 text-xs text-muted-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50 [&::-webkit-details-marker]:hidden">
          Details
          <ChevronDown
            aria-hidden
            className="size-3.5 transition-transform duration-150 group-open:rotate-180"
          />
        </summary>
        <p className="mt-1 font-mono text-xs break-words text-muted-foreground">
          {errorMessage(error)}
        </p>
      </details>
    </Alert>
  );
}
