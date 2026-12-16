/**
 * Connecting the app with a QR code (docs/auth.md, "Pairing with a QR code"): the web shows
 * `earmark://connect?server=<url>&pair=<code>`, and the app reads it back from the camera
 * or the deep link.
 */

/** The link the QR code holds: the server to connect to, and the one-time pairing code. */
export const connectLink = (server: string, code: string) =>
  `earmark://connect?${new URLSearchParams({ server, pair: code })}`;

/** What a scanned or opened link asks the app to connect to; none if it isn't one. */
export function readConnectLink(
  link: string,
): { server: string; code: string } | undefined {
  let url: URL;
  try {
    url = new URL(link);
  } catch {
    return undefined;
  }
  // WebKit and Node disagree on where a custom scheme's "connect" goes (host or path).
  const at = `${url.host}${url.pathname}`.replace(/^\/+/, "");
  const server = url.searchParams.get("server");
  const code = url.searchParams.get("pair");
  if (url.protocol !== "earmark:" || at !== "connect" || !server || !code)
    return undefined;
  if (!/^https?:\/\//.test(server)) return undefined;
  return { server, code };
}

/**
 * Whether tokens to `server` would cross the internet in the clear: `http://` to an address
 * that isn't this device or a home network's (loopback, private ranges, `.local`).
 */
export function inTheClear(server: string): boolean {
  let url: URL;
  try {
    url = new URL(server);
  } catch {
    return false;
  }
  if (url.protocol !== "http:") return false;
  const host = url.hostname.replace(/^\[|\]$/g, "").toLowerCase();
  const home =
    host === "localhost" ||
    host.endsWith(".local") ||
    /^127\./.test(host) ||
    /^10\./.test(host) ||
    /^192\.168\./.test(host) ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(host) ||
    /^169\.254\./.test(host) ||
    host === "::1" ||
    /^f[cd][0-9a-f]{2}:/.test(host) ||
    /^fe80:/.test(host);
  return !home;
}
