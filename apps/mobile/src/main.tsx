import { errorMessage, syncPreferences } from "@repo/screens/account";
import { APPEARANCE_KEY, watchTheme } from "@repo/screens/appearance";
import { BookScreen } from "@repo/screens/book";
import {
  BookPage,
  type Opening,
  opening,
  spent,
} from "@repo/screens/book-page";
import { httpClient } from "@repo/screens/http-client";
import { LibraryScreen } from "@repo/screens/library";
import type { Filter } from "@repo/screens/library-state";
import { handled, isNewLink, readConnectLink } from "@repo/screens/pairing";
import {
  AccountSettings,
  AppearanceSettings,
  LibrarySettings,
  ServerSettings,
  type SettingsPage,
  SettingsScreen,
} from "@repo/screens/settings";
import { ConfirmConnect, ConnectScreen } from "@repo/screens/sign-in";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import {
  Format,
  requestPermissions,
  scan,
} from "@tauri-apps/plugin-barcode-scanner";
import { getCurrent, onOpenUrl } from "@tauri-apps/plugin-deep-link";
import { StrictMode, useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";

// The theme class on <html> before the first render, as the web app's shell does.
watchTheme(APPEARANCE_KEY);

/** Where requests go: the app's own protocol, which forwards them to the server with the
 * access token (src-tauri/src/lib.rs). */
const base = convertFileSrc("", "earmark-server").replace(/\/$/, "");

type Screen =
  | { to: "library" }
  | { to: "settings"; page?: SettingsPage }
  | { to: "library-settings"; review?: boolean }
  | { to: "book"; id: string }
  | ({ to: "read"; id: string } & Opening);

/** Signed out (the device revoked, its tokens refused): back to the first run. */
const forget = () => invoke("disconnect").then(() => location.reload());

const { client, createPlayer } = httpClient(base, forget);

/** Signed in, waiting for "Connect to <server> as <username>?". */
type Asked = { server: string; username: string };

/**
 * Signs in with what a link brings: a QR code's `earmark://connect` (the camera or the
 * scanner), or the browser's `earmark://auth` back from its sign-in.
 */
async function signInWith(link: string): Promise<Asked | undefined> {
  const pairing = readConnectLink(link);
  if (pairing) return invoke("pair", pairing);
  const url = new URL(link);
  const code = url.searchParams.get("code");
  const state = url.searchParams.get("state");
  if (url.protocol === "earmark:" && code && state)
    return invoke("finish", { code, state });
  throw new Error("That isn't a code from Earmark's Settings › Devices.");
}

/** Scans the QR code from Settings › Devices with the camera: the link it holds. */
async function scanCode() {
  if ((await requestPermissions()) !== "granted")
    throw new Error(
      "Earmark needs the camera to scan the code. Allow it in the iPhone's Settings › Earmark.",
    );
  return (await scan({ formats: [Format.QRCode] })).content;
}

/** The signed-in user's settings from the server, as the web app's shell loads them. */
const loadPreferences = () =>
  client.auth().then((a) => a.user && syncPreferences(client, a.user));

function App() {
  // The server's address, `null` before the first run is done.
  const [server, setServer] = useState<string | null>();
  const [asked, setAsked] = useState<Asked>();
  const [error, setError] = useState<string>();
  const [screen, go] = useState<Screen>({ to: "library" });
  // Kept here, so the library's chip is still on after a book.
  const [filter, setFilter] = useState<Filter | "">("");
  const open = useCallback(async (link: () => Promise<string>) => {
    setError(undefined);
    try {
      const a = await signInWith(await link());
      if (a) setAsked(a);
    } catch (e) {
      setError(errorMessage(e));
    }
  }, []);
  useEffect(() => {
    invoke<string | null>("server").then((url) => {
      setServer(url);
      if (url !== null) loadPreferences();
    });
    // The link that launched the app, once, then each one opened while it runs.
    // The current link, unless it was handled before a reload (StrictMode's second
    // effect, Connect, a sign-out); then each one opened while the app runs.
    const opened = (link: string | undefined) => {
      if (!link) return;
      handled(link, sessionStorage);
      open(async () => link);
    };
    getCurrent().then((urls) => {
      const link = urls?.[0];
      if (link && isNewLink(link, sessionStorage)) opened(link);
    });
    const off = onOpenUrl((urls) => opened(urls[0]));
    return () => {
      off.then((stop) => stop());
    };
  }, [open]);

  if (server === undefined) return null;
  if (asked)
    return (
      <ConfirmConnect
        server={asked.server}
        username={asked.username}
        // The library, settings and theme start over for the server just connected to.
        onConnect={() => invoke("keep").then(() => location.reload())}
        onCancel={() =>
          invoke("discard")
            .catch(console.warn)
            .finally(() => setAsked(undefined))
        }
      />
    );
  if (server === null)
    return (
      <ConnectScreen
        error={error}
        onScan={() => open(scanCode)}
        onBrowser={(server) => invoke("browser", { server })}
      />
    );
  return (
    <>
      {error && (
        // A link that failed while connected: the screens below stay as they were.
        <div
          role="alert"
          className="fixed inset-x-4 top-[calc(env(safe-area-inset-top)+0.5rem)] z-50 flex items-start gap-3 rounded-md bg-destructive p-3 text-sm text-white shadow-lg"
        >
          <p className="flex-1">{error}</p>
          <button
            type="button"
            className="font-medium underline"
            onClick={() => setError(undefined)}
          >
            Dismiss
          </button>
        </div>
      )}
      {page()}
    </>
  );

  function page() {
    // For what a screen that can't load says.
    const reach = { server: new URL(server as string).host, iPhone: true };
    switch (screen.to) {
      case "library":
        return (
          <LibraryScreen
            client={client}
            {...reach}
            onOpen={(id, mode) => go({ to: "read", id, ...opening(mode) })}
            onBook={(id) => go({ to: "book", id })}
            onSettings={() => go({ to: "settings" })}
            onReview={() => go({ to: "library-settings", review: true })}
            filter={filter}
            onFilter={setFilter}
          />
        );
      case "settings":
        return settings(screen.page);
      case "library-settings":
        return (
          <LibrarySettings
            client={client}
            {...reach}
            review={screen.review}
            onBack={() => go({ to: "settings", page: "server" })}
          />
        );
      case "book":
        return (
          <BookPage
            key={screen.id}
            client={client}
            {...reach}
            bookId={screen.id}
            onOpen={(mode, at) =>
              go({ to: "read", id: screen.id, ...opening(mode, at) })
            }
            onBook={(id) => go({ to: "book", id })}
            onBack={() => go({ to: "library" })}
          />
        );
      case "read":
        return (
          <BookScreen
            key={screen.id}
            client={client}
            createPlayer={createPlayer}
            {...reach}
            bookId={screen.id}
            mode={screen.mode}
            block={screen.block}
            ms={screen.ms}
            onOpened={() => go({ to: "read", id: screen.id, ...spent(screen) })}
            onBack={() => go({ to: "book", id: screen.id })}
          />
        );
    }
  }

  /** Settings' list, or one of its pages, which go back to it. */
  function settings(at: SettingsPage | undefined) {
    const list = () => go({ to: "settings" });
    // What a device's token may not do opens on the web, at the server the app is on.
    const app = {
      server: server as string,
      onWeb: (path: string) => invoke("web", { path }).catch(console.warn),
    };
    switch (at) {
      case undefined:
        return (
          <SettingsScreen
            client={client}
            onBack={() => go({ to: "library" })}
            onOpen={(page) => go({ to: "settings", page })}
          />
        );
      case "appearance":
        return <AppearanceSettings onBack={list} />;
      case "account":
        return (
          <AccountSettings
            client={client}
            app={app}
            onBack={list}
            // The device is revoked on the server already; this forgets its tokens.
            onSignedOut={forget}
          />
        );
      case "server":
        return (
          <ServerSettings
            client={client}
            app={app}
            onBack={list}
            onLibrary={() => go({ to: "library-settings" })}
          />
        );
    }
  }
}

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
