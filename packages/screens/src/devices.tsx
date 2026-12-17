import { Button } from "@repo/ui/components/button";
import { QRCodeSVG } from "qrcode.react";
import { useCallback, useEffect, useState } from "react";
import { dateTime, useAct, useLoaded } from "./account";
import { RevokeList } from "./api-keys";
import type { DataClient } from "./client";
import { connectLink } from "./pairing";
import { clock } from "./player";
import { type App, OnTheWeb } from "./section";

/**
 * Settings › Account › Devices: where the app is signed in, by the name it gave, with when
 * and where from it last signed in or got new tokens. Revoking one signs it out at once.
 * `app`: shown in the app, which can't make the code to connect a phone.
 */
export function Devices({ client, app }: { client: DataClient; app?: App }) {
  const [devices, reload] = useLoaded(
    useCallback(() => client.devices(), [client]),
  );
  const [act, error] = useAct(reload);
  return (
    <div className="space-y-4">
      {app ? (
        // A device mustn't make more devices: the server asks for a browser's session.
        <OnTheWeb app={app} path="/settings/account#devices">
          To connect another phone, show its code on the web.
        </OnTheWeb>
      ) : (
        <ConnectPhone client={client} onConnected={reload} />
      )}
      {devices?.length === 0 && (
        <p className="text-sm text-muted-foreground">
          The app isn't signed in on any device.
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <RevokeList
        items={devices}
        title={(d) =>
          d.current ? (
            <>
              {d.name}{" "}
              <span className="font-normal text-muted-foreground">
                · This device
              </span>
            </>
          ) : (
            d.name
          )
        }
        facts={(d) =>
          [
            `Signed in ${dateTime(d.createdAt)}`,
            `Last signed in or refreshed ${dateTime(d.lastUsedAt)}`,
            d.ip && `from ${d.ip}`,
          ]
            .filter(Boolean)
            .join(" · ")
        }
        onRevoke={(d) => act(() => client.revokeDevice(d.id))}
      />
    </div>
  );
}

/** A code shown: its link, the server it names, and when it stops working (ms). */
type Shown = { link: string; server: string; until: number };

/**
 * Connect a phone: a QR code the app (or the phone's camera) scans to sign in, with no
 * typing. The code works once, for three minutes, so it stays hidden until asked for.
 * `onConnected`: the list may have a new device; asked when the code is put away.
 */
function ConnectPhone({
  client,
  onConnected,
}: {
  client: DataClient;
  onConnected: () => void;
}) {
  const [shown, setShown] = useState<Shown>();
  const [now, setNow] = useState(Date.now);
  const [act, error] = useAct(onConnected);
  const show = () =>
    act(async () => {
      const p = await client.pairingCode();
      const server = p.server ?? location.origin;
      setShown({
        link: connectLink(server, p.code),
        server,
        until: Date.now() + (p.expiresIn ?? 0) * 1000,
      });
      setNow(Date.now());
    });
  const left = shown ? Math.max(0, Math.ceil((shown.until - now) / 1000)) : 0;
  const ticking = left > 0;
  useEffect(() => {
    if (!ticking) return;
    const tick = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(tick);
  }, [ticking]);
  const hide = () => {
    setShown(undefined);
    onConnected();
  };
  return (
    <div className="space-y-3 rounded-md border p-3">
      <h3 className="text-sm font-medium">Connect a phone</h3>
      <p className="text-sm text-muted-foreground">
        In the Earmark app, tap Scan QR code, or point the phone's camera at the
        code. Only show it to the phone you're connecting.
      </p>
      {shown && left > 0 && (
        <>
          <div
            role="img"
            aria-label="QR code to connect a phone"
            className="w-fit rounded-md bg-white p-2"
          >
            <QRCodeSVG value={shown.link} size={192} />
          </div>
          <p className="text-sm" role="timer">
            Works for {clock(left * 1000)} more, once.
          </p>
          <p className="text-sm break-all text-muted-foreground">
            Server: {shown.server}
          </p>
        </>
      )}
      {shown && left === 0 && (
        <p className="text-sm text-muted-foreground">The code expired.</p>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <Button size="sm" variant="outline" onClick={show}>
          {shown ? "New code" : "Show code"}
        </Button>
        {shown && (
          <Button size="sm" variant="ghost" onClick={hide}>
            Done
          </Button>
        )}
      </div>
    </div>
  );
}
