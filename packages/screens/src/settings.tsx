import { Button } from "@repo/ui/components/button";
import { Switch } from "@repo/ui/components/switch";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import { ArrowLeft } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { forgetPreferences, useAuth } from "./account";
import { ApiKeys } from "./api-keys";
import { type Appearance, useAppearance } from "./appearance";
import type { DataClient } from "./client";
import { signInError } from "./sign-in";
import { Activity, Users } from "./users";

export function SettingsScreen({
  client,
  onBack,
  onSignedOut,
  onConnect,
  error,
}: {
  client: DataClient;
  onBack: () => void;
  /** `logoutUrl`: where to end the provider's session too. */
  onSignedOut: (logoutUrl?: string | null) => void;
  /** Goes to the provider to connect it to this account. */
  onConnect: () => void;
  /** Why connecting the provider failed: the server's `?error=` and `?detail=`. */
  error?: { code: string; detail?: string };
}) {
  const [appearance, update] = useAppearance();
  const auth = useAuth(client);
  const [version, setVersion] = useState<string>();
  useEffect(() => {
    let live = true;
    // Without the server's version the line is left out; nothing else depends on it.
    client.health().then(
      (h) => live && setVersion(h.version),
      () => {},
    );
    return () => {
      live = false;
    };
  }, [client]);
  return (
    <main className="mx-auto max-w-xl space-y-6 p-5">
      <div className="flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon-lg"
          aria-label="Back"
          onClick={onBack}
        >
          <ArrowLeft />
        </Button>
        <h1 className="text-xl font-semibold">Settings</h1>
      </div>
      <section aria-labelledby="appearance" className="space-y-5">
        <h2 id="appearance" className="text-lg font-semibold">
          Appearance
        </h2>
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
      </section>
      {auth && (
        <Section id="account" title="Account">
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
        </Section>
      )}
      {auth?.user && !auth.disabled && (
        <Section id="api-keys" title="API keys">
          <ApiKeys client={client} />
        </Section>
      )}
      {auth?.user?.role === "admin" && !auth.disabled && (
        <>
          <Section id="users" title="Users">
            <Users client={client} />
          </Section>
          <Section id="activity" title="Activity">
            <Activity client={client} />
          </Section>
        </>
      )}
      {version && (
        <p className="text-sm text-muted-foreground">Earmark {version}</p>
      )}
    </main>
  );
}

function Section({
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
