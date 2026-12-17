import { Button } from "@repo/ui/components/button";
import type { ReactNode } from "react";

/** A titled part of a settings page. */
export function Section({
  id,
  title,
  children,
}: {
  id: string;
  title: string;
  children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="space-y-3">
      <h2 id={id} className="text-lg font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

/**
 * In the app: what its device token may not do (`session_required` from the server), with
 * a link to the same place in the server's web app. `path`: e.g. `/settings/account`.
 */
export type App = { server: string; onWeb: (path: string) => void };

/** Says why something is on the web only, and opens it there. */
export function OnTheWeb({
  app,
  path,
  children,
}: {
  app: App;
  path: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <p className="text-sm text-muted-foreground">{children}</p>
      <Button size="sm" variant="outline" onClick={() => app.onWeb(path)}>
        Open on the web
      </Button>
    </div>
  );
}
