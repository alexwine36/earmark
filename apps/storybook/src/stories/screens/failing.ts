import type { DataClient } from "@repo/screens/client";
import { mockClient } from "@repo/screens/mock-client";

/** Rejects as the HTTP client does when the server (or the app's proxy) answers `code`. */
export const refused = (code: string, message: string, status: number) => () =>
  Promise.reject(Object.assign(new Error(message), { code, status }));

/** The mobile app's answer when its token refresh gets no answer (#133). */
export const unreachable = refused(
  "unreachable",
  "The server can't be reached: error sending request for url (https://earmark.example.com/api/auth/mobile/token): client error (Connect): No route to host (os error 65)",
  502,
);

/** `client` (the mock by default) with `method` (the library by default) failing with `fail` the first time. */
export function failsOnce(
  fail: () => Promise<never>,
  method: "listBooks" | "getBook" | "jobs" = "listBooks",
  client: DataClient = mockClient(),
): DataClient {
  let tries = 0;
  const answer = client[method] as (id: string) => Promise<unknown>;
  return {
    ...client,
    [method]: (id: string) => (tries++ ? answer.call(client, id) : fail()),
  };
}
