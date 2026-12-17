import { redirect, syncPreferences } from "@repo/screens/account";
import { themeScript } from "@repo/screens/appearance";
import type { AuthStatus } from "@repo/screens/client";
import { Sidebar } from "@repo/screens/sidebar";
import {
  createRootRoute,
  HeadContent,
  Outlet,
  ScriptOnce,
  Scripts,
  useLocation,
  useNavigate,
} from "@tanstack/react-router";
import { type ReactNode, useEffect, useState } from "react";
import { httpClient } from "../api";
import styles from "../styles.css?url";

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      {
        name: "viewport",
        // cover: the page runs under an iPhone's notch; globals.css keeps the content clear.
        content: "width=device-width, initial-scale=1, viewport-fit=cover",
      },
      { title: "Earmark" },
    ],
    links: [
      { rel: "stylesheet", href: styles },
      { rel: "icon", href: "/favicon.svg", type: "image/svg+xml" },
    ],
  }),
  component: Gate,
  shellComponent: Shell,
});

/**
 * Asks the server who is signed in before showing anything: in setup, the setup page;
 * signed out, the sign-in page; otherwise on, with the user's settings.
 */
function Gate() {
  const [auth, setAuth] = useState<AuthStatus | "unreachable">();
  const { pathname, href, searchStr } = useLocation();
  const navigate = useNavigate();
  useEffect(() => {
    httpClient.auth().then(
      (a) => {
        if (a.user) syncPreferences(httpClient, a.user);
        setAuth(a);
      },
      // The pages say what they can't load.
      () => setAuth("unreachable"),
    );
  }, []);
  const to =
    auth && auth !== "unreachable" ? redirect(auth, pathname, href) : undefined;
  useEffect(() => {
    if (to) navigate({ href: to, replace: true });
  }, [to, navigate]);
  if (!auth || to) return null;
  // The library and settings get the wide screens' sidebar; a book keeps its focus.
  return pathname === "/" || pathname.startsWith("/settings") ? (
    <Sidebar
      client={httpClient}
      current={pathname + (pathname === "/" ? searchStr : "")}
      onGo={(href) => navigate({ href })}
    >
      <Outlet />
    </Sidebar>
  ) : (
    <Outlet />
  );
}

function Shell({ children }: { children: ReactNode }) {
  return (
    // The theme script sets a class on <html> before React hydrates it.
    <html lang="en" suppressHydrationWarning>
      <head>
        <HeadContent />
        {/* Server only: Function#toString differs between the SSR and client builds. */}
        <ScriptOnce>{themeScript}</ScriptOnce>
      </head>
      <body>
        {children}
        <Scripts />
      </body>
    </html>
  );
}
