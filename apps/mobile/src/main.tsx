import { syncPreferences } from "@repo/screens/account";
import { themeScript } from "@repo/screens/appearance";
import { BookScreen } from "@repo/screens/book";
import { BookPage } from "@repo/screens/book-page";
import type { Mode } from "@repo/screens/client";
import { httpClient } from "@repo/screens/http-client";
import { LibraryScreen } from "@repo/screens/library";
import { AppearanceSettings } from "@repo/screens/settings";
import { ConnectScreen } from "@repo/screens/sign-in";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "./styles.css";

// The theme class on <html> before the first render, as the web app's shell does.
new Function(themeScript)();

/** Where requests go: the app's own protocol, which forwards them to the server with the
 * API key (src-tauri/src/lib.rs). */
const base = convertFileSrc("", "earmark-server").replace(/\/$/, "");

type Screen =
  | { to: "library" }
  | { to: "settings" }
  | { to: "book"; id: string }
  | { to: "read"; id: string; mode?: Mode; block?: string; ms?: number };

/** A key that stops working (revoked, expired) sends the app back to the first run. */
const forget = () => invoke("disconnect").then(() => location.reload());

const { client, createPlayer } = httpClient(base, forget);

/** Saves the server and key, and keeps them only if the server lets the key in. */
async function connect(url: string, key: string) {
  await invoke("connect", { url, key });
  const auth = await client.auth().catch(async (e) => {
    await invoke("disconnect");
    throw e;
  });
  if (!auth.user) {
    await invoke("disconnect");
    throw new Error("The server didn't accept that API key.");
  }
}

function App() {
  const [connected, setConnected] = useState<boolean>();
  const [screen, go] = useState<Screen>({ to: "library" });
  useEffect(() => {
    invoke<string | null>("server").then((url) => setConnected(url !== null));
  }, []);
  useEffect(() => {
    if (connected)
      client.auth().then((a) => a.user && syncPreferences(client, a.user));
  }, [connected]);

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
          onOpen={(id, mode) => go({ to: "read", id, mode })}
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
          onOpen={(mode, at) => go({ to: "read", id: screen.id, mode, ...at })}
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
          // Opened where it said: the mode stays, the place goes (as the web's route does).
          onOpened={() => go({ to: "read", id: screen.id, mode: screen.mode })}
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
