// Wide screens' sidebar for the library and settings (docs/ux.md, "Wide screens").
import { cn } from "@repo/ui/lib/utils";
import type { MouseEvent, ReactNode } from "react";
import type { DataClient } from "./client";
import { ReviewDot } from "./library";
import { FILTERS, type Filter } from "./library-state";
import { PAGES, useSettingsPages, useVersion } from "./settings";

/** Where a sidebar entry goes, as a web path: the library at a filter, or a settings page. */
export const libraryHref = (filter: Filter | "") =>
  filter ? `/?filter=${filter}` : "/";

/**
 * The page beside a sidebar, shown from 64rem of width (`@5xl/shell`): the library and its
 * filters, and the settings pages. Narrower, only the page. `current` is the open page's
 * path; `onGo` follows an entry in the app, while each stays a link to open in a new tab.
 */
export function Sidebar({
  client,
  current,
  onGo,
  children,
}: {
  client: DataClient;
  current: string;
  onGo: (href: string) => void;
  children: ReactNode;
}) {
  const pages = useSettingsPages(client);
  // Server, and its Library, are for admins.
  const admin = pages.includes("server");
  const version = useVersion(client);
  const link = (href: string, label: ReactNode, className?: string) => (
    <a
      href={href}
      aria-current={href === current ? "page" : undefined}
      onClick={(e: MouseEvent) => {
        // A new tab or window goes to the browser.
        if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey)
          return;
        e.preventDefault();
        onGo(href);
      }}
      className={cn(
        "flex items-center gap-2 rounded-md px-3 py-1.5 text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring aria-[current=page]:bg-accent aria-[current=page]:font-semibold",
        className,
      )}
    >
      {label}
    </a>
  );
  const heading = "px-3 pt-4 pb-1 text-xs font-semibold text-muted-foreground";
  return (
    <div className="@container/shell">
      <div className="flex">
        <nav
          aria-label="Sidebar"
          className="sticky top-0 hidden h-dvh w-60 shrink-0 flex-col overflow-y-auto border-r p-3 @5xl/shell:flex"
        >
          <ul>
            <li>{link(libraryHref(""), "Library", "font-medium")}</li>
            {(Object.keys(FILTERS) as Filter[]).map((f) => (
              <li key={f}>
                {link(
                  libraryHref(f),
                  <>
                    {FILTERS[f].label}
                    {f === "needsReview" && <ReviewDot />}
                  </>,
                  "pl-6",
                )}
              </li>
            ))}
          </ul>
          <h2 className={heading}>Settings</h2>
          <ul>
            {pages.map((p) => (
              <li key={p}>{link(`/settings/${p}`, PAGES[p])}</li>
            ))}
            {admin && (
              <li>{link("/settings/server/library", "Library", "pl-6")}</li>
            )}
          </ul>
          {version && (
            <p className="mt-auto px-3 pt-4 text-xs text-muted-foreground">
              Earmark {version}
            </p>
          )}
        </nav>
        <div className="min-w-0 flex-1">{children}</div>
      </div>
    </div>
  );
}
