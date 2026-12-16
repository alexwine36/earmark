import { useCallback } from "react";
import { dateTime, useAct, useLoaded } from "./account";
import { RevokeList } from "./api-keys";
import type { DataClient } from "./client";

/**
 * Settings › Account › Devices: where the app is signed in, by the name it gave, with when
 * and where from it last signed in or got new tokens. Revoking one signs it out at once.
 */
export function Devices({ client }: { client: DataClient }) {
  const [devices, reload] = useLoaded(
    useCallback(() => client.devices(), [client]),
  );
  const [act, error] = useAct(reload);
  return (
    <div className="space-y-4">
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
