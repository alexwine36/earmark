import { syncPreferences } from "@repo/screens/account";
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
import { AppearanceSettings } from "@repo/screens/settings";
import { ConnectScreen } from "@repo/screens/sign-in";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";

// The theme class on <html> before the first render, as the web app's shell does.
watchTheme(APPEARANCE_KEY);

/** Where requests go: the app's own protocol, which forwards them to the server with the
 * API key (src-tauri/src/lib.rs). */
const base = convertFileSrc("", "earmark-server").replace(/\/$/, "");

type Screen =
  | { to: "library" }
  | { to: "settings" }
  | { to: "book"; id: string }
  | ({ to: "read"; id: string } & Opening);

/** A key that stops working (revoked, expired) sends the app back to the first run. */
const forget = () => invoke("disconnect").then(() => location.reload());

const { client, createPlayer } = httpClient(base, forget);

/** Saves the server and key, and keeps them only if the server lets the key in. */
async function connect(url: string, key: string) {
  await invoke("connect", { url, key });
  try {
    const { user } = await client.auth();
    if (!user) throw new Error("The server didn't accept that API key.");
    syncPreferences(client, user);
  } catch (e) {
    await invoke("disconnect");
    throw e;
  }
}

/** The signed-in user's settings from the server, as the web app's shell loads them. */
const loadPreferences = () =>
  client.auth().then((a) => a.user && syncPreferences(client, a.user));

function App() {
  const [connected, setConnected] = useState<boolean>();
  const [screen, go] = useState<Screen>({ to: "library" });
  useEffect(() => {
    invoke<string | null>("server").then((url) => {
      setConnected(url !== null);
      if (url !== null) loadPreferences();
    });
  }, []);

  if (connected === undefined) return null;
  if (!connected)
    return (
      <ConnectScreen onConnect={connect} onDone={() => setConnected(true)} />
    );
  switch (screen.to) {
    case "library":
      return (
        <LibraryScreen
          client={client}
          onOpen={(id, mode) => go({ to: "read", id, ...opening(mode) })}
          onBook={(id) => go({ to: "book", id })}
          onSettings={() => go({ to: "settings" })}
        />
      );
    case "settings":
      return <AppearanceSettings onBack={() => go({ to: "library" })} />;
    case "book":
      return (
        <BookPage
          key={screen.id}
          client={client}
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

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
