import { signInUrl } from "@repo/screens/account";
import { httpClient as makeHttpClient } from "@repo/screens/http-client";

/** The server's API, same origin (in dev, vite proxies `/api` to the server); a session that
 * ran out goes to sign in. */
export const { client: httpClient, createPlayer } = makeHttpClient("", () =>
  location.assign(signInUrl(location.pathname + location.search)),
);

type Failed = { error?: string; detail?: string };

/** The account pages' search: why the provider's sign-in failed, if it did. */
export const failedSearch = (s: Record<string, unknown>): Failed => ({
  error: typeof s.error === "string" ? s.error : undefined,
  detail: typeof s.detail === "string" ? s.detail : undefined,
});

/** That failure as the screens take it. */
export const failure = (search: Failed) =>
  search.error ? { code: search.error, detail: search.detail } : undefined;

/** The account screens' provider props, from the page's search; `next`: where to end up. */
export const providerProps = (search: Failed, next = "/", mobile?: string) => ({
  onProvider: () =>
    location.assign(
      `/api/auth/oidc/start?${mobile ? "mobile" : "next"}=${encodeURIComponent(mobile ?? next)}`,
    ),
  error: failure(search),
});
