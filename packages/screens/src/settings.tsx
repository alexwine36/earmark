import { Button } from "@repo/ui/components/button";
import { Switch } from "@repo/ui/components/switch";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import { ArrowLeft, ChevronRight } from "lucide-react";
import { type ReactNode, useCallback } from "react";
import { forgetPreferences, isAdmin, useAuth, useLoaded } from "./account";
import { ApiKeys } from "./api-keys";
import { type Appearance, useAppearance } from "./appearance";
import type { DataClient } from "./client";
import { Devices } from "./devices";
import { ServerJobs } from "./jobs";
import type { Reach } from "./load-failed";
import { LibraryMatches } from "./matches";
import { type App, OnTheWeb, Section } from "./section";
import { signInError } from "./sign-in";
import { Activity, Users } from "./users";

/** Settings' pages, each at `/settings/<page>`, by title. */
export const PAGES = {
  appearance: "Appearance",
  account: "Account",
  server: "Server",
};
export type SettingsPage = keyof typeof PAGES;

/** The settings pages this user sees: Server only for admins. */
export function useSettingsPages(client: DataClient) {
  const admin = isAdmin(useAuth(client));
  return (Object.keys(PAGES) as SettingsPage[]).filter(
    (p) => p !== "server" || admin,
  );
}

/** The server's version; undefined until it says, or if it can't (nothing depends on it). */
export const useVersion = (client: DataClient) =>
  useLoaded(useCallback(() => client.health(), [client]))[0]?.version;

/** Settings: a list of its pages, and the server's version. */
export function SettingsScreen({
  client,
  onBack,
  onOpen,
}: {
  client: DataClient;
  onBack: () => void;
  onOpen: (page: SettingsPage) => void;
}) {
  const pages = useSettingsPages(client);
  const version = useVersion(client);
  return (
    <Page title="Settings" onBack={onBack}>
      <nav aria-label="Settings">
        <ul className="divide-y rounded-lg border">
          {pages.map((page) => (
            <li key={page}>
              <PageLink onOpen={() => onOpen(page)}>{PAGES[page]}</PageLink>
            </li>
          ))}
        </ul>
      </nav>
      {version && (
        <p className="text-sm text-muted-foreground">Earmark {version}</p>
      )}
    </Page>
  );
}

/** Settings › Appearance: theme, tint from cover and library size. */
export function AppearanceSettings({ onBack }: { onBack: () => void }) {
  const [appearance, update] = useAppearance();
  return (
    <Page title={PAGES.appearance} onBack={onBack}>
      <fieldset>
        <legend className="mb-2 text-sm font-semibold">Theme</legend>
        <ToggleGroup
          type="single"
          aria-label="Theme"
          value={appearance.theme}
          onValueChange={(v) =>
            v && update({ theme: v as Appearance["theme"] })
          }
        >
          <ToggleGroupItem value="dark">Dark</ToggleGroupItem>
          <ToggleGroupItem value="light">Light</ToggleGroupItem>
          <ToggleGroupItem value="system">System</ToggleGroupItem>
        </ToggleGroup>
      </fieldset>
      <div className="flex items-start gap-3">
        <Switch
          id="tint-from-cover"
          checked={appearance.tint}
          onCheckedChange={(tint) => update({ tint })}
          aria-describedby="tint-from-cover-detail"
          className="mt-0.5"
        />
        <label htmlFor="tint-from-cover">
          <span className="block font-medium">Tint from cover</span>
          <span
            id="tint-from-cover-detail"
            className="block text-sm text-muted-foreground"
          >
            Colours the Continue header, the book page and the player from the
            book's cover.
          </span>
        </label>
      </div>
      <fieldset>
        <legend className="mb-2 text-sm font-semibold">Library size</legend>
        <ToggleGroup
          type="single"
          aria-label="Library size"
          value={appearance.librarySize}
          onValueChange={(v) =>
            v && update({ librarySize: v as Appearance["librarySize"] })
          }
        >
          <ToggleGroupItem value="compact">Compact</ToggleGroupItem>
          <ToggleGroupItem value="large">Large</ToggleGroupItem>
          <ToggleGroupItem value="list">List</ToggleGroupItem>
        </ToggleGroup>
      </fieldset>
    </Page>
  );
}

/** Settings › Account: who is signed in, the sign-in provider, their devices and API keys. */
export function AccountSettings({
  client,
  onBack,
  onSignedOut,
  onConnect,
  error,
  app,
}: {
  client: DataClient;
  onBack: () => void;
  /** `logoutUrl`: where to end the provider's session too. */
  onSignedOut: (logoutUrl?: string | null) => void;
  /** Goes to the provider to connect it to this account (not in the `app`, which links to the web). */
  onConnect?: () => void;
  /** Why connecting the provider failed: the server's `?error=` and `?detail=`. */
  error?: { code: string; detail?: string };
  /** In the app: the server it's connected to, and what only the web can do. */
  app?: App;
}) {
  const auth = useAuth(client);
  return (
    <Page title={PAGES.account} onBack={onBack}>
      {app && (
        <p className="text-sm break-all text-muted-foreground">
          Connected to {app.server}
        </p>
      )}
      {auth && (
        <>
          {auth.disabled ? (
            <p className="text-muted-foreground">
              Sign-in is off: anyone who can reach the server can use it.
            </p>
          ) : (
            <div className="flex items-center justify-between gap-3">
              <p>
                Signed in as{" "}
                <span className="font-medium">{auth.user?.username}</span>
              </p>
              <Button
                variant="outline"
                onClick={async () => {
                  const out = await client.signOut().catch((e) => {
                    console.warn("signing out failed:", e);
                  });
                  forgetPreferences();
                  onSignedOut(out?.logoutUrl);
                }}
              >
                Sign out
              </Button>
            </div>
          )}
          {auth.oidc &&
            !auth.disabled &&
            (auth.user?.oidcLinked ? (
              <p className="text-sm text-muted-foreground">
                The sign-in provider is connected to this account.
              </p>
            ) : app ? (
              <OnTheWeb app={app} path="/settings/account">
                Connect {auth.oidc.buttonText} on the web.
              </OnTheWeb>
            ) : (
              <Button variant="outline" onClick={onConnect}>
                Connect {auth.oidc.buttonText}
              </Button>
            ))}
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {signInError(error.code, error.detail)}
            </p>
          )}
        </>
      )}
      {auth?.user && !auth.disabled && (
        <>
          <Section id="devices" title="Devices">
            <Devices client={client} app={app} />
          </Section>
          <Section id="api-keys" title="API keys">
            {app ? (
              <OnTheWeb app={app} path="/settings/account#api-keys">
                API keys are made and revoked on the web.
              </OnTheWeb>
            ) : (
              <ApiKeys client={client} />
            )}
          </Section>
        </>
      )}
    </Page>
  );
}

/**
 * Settings › Server, for admins: Library, and with sign-in on, Users and Activity. The app
 * sends anyone else to the list (`redirect`), and the server refuses them anyway.
 */
export function ServerSettings({
  client,
  onBack,
  onLibrary,
  onJobs,
  app,
}: {
  client: DataClient;
  onBack: () => void;
  /** Opens Settings › Server › Library. */
  onLibrary: () => void;
  /** Opens Settings › Server › Jobs; without it (the app), there's no link. */
  onJobs?: () => void;
  /** In the app, Activity is on the web only. */
  app?: App;
}) {
  const auth = useAuth(client);
  return (
    <Page title={PAGES.server} onBack={onBack}>
      {isAdmin(auth) && (
        <>
          <nav aria-label="Server">
            <ul className="divide-y rounded-lg border">
              <li>
                <PageLink onOpen={onLibrary}>Library</PageLink>
              </li>
              {onJobs && (
                <li>
                  <PageLink onOpen={onJobs}>Jobs</PageLink>
                </li>
              )}
            </ul>
          </nav>
          {!auth?.disabled && (
            <>
              <Section id="users" title="Users">
                <Users client={client} />
              </Section>
              <Section id="activity" title="Activity">
                {app ? (
                  <OnTheWeb app={app} path="/settings/server#activity">
                    The audit log is on the web.
                  </OnTheWeb>
                ) : (
                  <Activity client={client} />
                )}
              </Section>
            </>
          )}
        </>
      )}
    </Page>
  );
}

/**
 * Settings › Server › Library, for admins: how the scan put each book together, and the
 * user's say in it. `review`: only the books that need review, to start with.
 */
export function LibrarySettings({
  client,
  onBack,
  review,
  server,
  iPhone,
}: {
  client: DataClient;
  onBack: () => void;
  review?: boolean;
} & Reach) {
  const auth = useAuth(client);
  return (
    <Page title="Library" onBack={onBack}>
      {isAdmin(auth) && (
        <LibraryMatches
          client={client}
          review={review}
          server={server}
          iPhone={iPhone}
        />
      )}
    </Page>
  );
}

/**
 * Settings › Server › Jobs, for admins: what the server is working on, what waits, and the
 * latest finished runs. `onBook` opens a book's page.
 */
export function JobsSettings({
  client,
  onBack,
  onBook,
  server,
  iPhone,
}: {
  client: DataClient;
  onBack: () => void;
  onBook: (id: string) => void;
} & Reach) {
  const auth = useAuth(client);
  return (
    <Page title="Jobs" onBack={onBack}>
      {isAdmin(auth) && (
        <ServerJobs
          client={client}
          onBook={onBook}
          server={server}
          iPhone={iPhone}
        />
      )}
    </Page>
  );
}

/** A row that opens another settings page. */
function PageLink({
  onOpen,
  children,
}: {
  onOpen: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onOpen}
      className="flex w-full items-center justify-between px-4 py-3 text-left font-medium hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
    >
      {children}
      <ChevronRight className="size-4 text-muted-foreground" />
    </button>
  );
}

/** A settings page: Back, its title, and what it holds. */
function Page({
  title,
  onBack,
  children,
}: {
  title: string;
  onBack: () => void;
  children: ReactNode;
}) {
  return (
    <main className="mx-auto max-w-xl space-y-6 p-5 @5xl/shell:mx-0 @5xl/shell:px-10">
      <div className="flex items-center gap-2">
        {/* Beside the sidebar, the sidebar is the way around. */}
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Back"
          onClick={onBack}
          className="@5xl/shell:hidden"
        >
          <ArrowLeft />
        </Button>
        <h1 className="text-xl font-semibold">{title}</h1>
      </div>
      {children}
    </main>
  );
}
