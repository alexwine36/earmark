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
  return serverHost(server) ? { server, code } : undefined;
}

/**
 * The host (and port) the user is shown for `server`, in its ASCII (punycode) form, or none
 * when the address could pass for another: not http(s), or with a user name
 * (`https://earmark.example.com@evil.net`), a path, a query or a fragment. The app's
 * `server_url` checks the same.
 */
export function serverHost(server: string): string | undefined {
  let url: URL;
  try {
    url = new URL(server);
  } catch {
    return undefined;
  }
  const plain =
    (url.protocol === "https:" || url.protocol === "http:") &&
    !url.username &&
    !url.password &&
    url.pathname === "/" &&
    !url.search &&
    !url.hash;
  return plain ? url.host : undefined;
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
  return !atHome(url.hostname.replace(/^\[|\]$/g, "").toLowerCase());
}

/** Whether `host` is this device or on a home or private network (a VPN's included). */
function atHome(host: string): boolean {
  // An IPv4 address written as IPv6 (::ffff:c0a8:114 is 192.168.1.20).
  const [, high, low] =
    /^::ffff:([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(host) ?? [];
  if (high && low) {
    const [hi, lo] = [Number.parseInt(high, 16), Number.parseInt(low, 16)];
    return atHome(`${hi >> 8}.${hi & 255}.${lo >> 8}.${lo & 255}`);
  }
  return (
    host === "localhost" ||
    // A single label (`nas`): only a local network's DNS answers it.
    !/[.:]/.test(host) ||
    /\.(local|lan|internal|home\.arpa)$/.test(host) ||
    /^127\./.test(host) ||
    /^10\./.test(host) ||
    /^192\.168\./.test(host) ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(host) ||
    /^169\.254\./.test(host) ||
    host === "::1" ||
    /^f[cd][0-9a-f]{2}:/.test(host) ||
    /^fe80:/.test(host) ||
    // Tailscale and other carrier-grade NAT: 100.64.0.0/10.
    /^100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(host)
  );
}
