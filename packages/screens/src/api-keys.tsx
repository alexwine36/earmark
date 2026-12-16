import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import {
  type FormEvent,
  type ReactNode,
  useCallback,
  useId,
  useState,
} from "react";
import { dateTime, useAct, useLoaded } from "./account";
import type { DataClient } from "./client";

/** How long a new key lasts, in days; 0: never expires. */
const EXPIRES = [
  ["0", "Never"],
  ["30", "30 days"],
  ["90", "90 days"],
  ["365", "1 year"],
] as const;

/** Settings › Account › API keys: the caller's keys, for scripts. A new one is shown once. */
export function ApiKeys({ client }: { client: DataClient }) {
  const [keys, reload] = useLoaded(
    useCallback(() => client.apiKeys(), [client]),
  );
  const [act, error] = useAct(reload);
  const [days, setDays] = useState("0");
  const [made, setMade] = useState<string>();
  const nameId = useId();
  const create = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const form = e.currentTarget;
    const name = String(new FormData(form).get("name"));
    const expiresAt =
      days === "0"
        ? null
        : Math.floor(Date.now() / 1000) + Number(days) * 86_400;
    act(async () => {
      setMade((await client.createApiKey(name, expiresAt)).key);
      form.reset();
    });
  };
  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        For scripts, such as a downloader asking for a rescan. Send it as{" "}
        <code>Authorization: Bearer</code>; it can do what you can.
      </p>
      <form className="space-y-3" onSubmit={create}>
        <div className="space-y-1.5">
          <label htmlFor={nameId} className="block text-sm font-medium">
            Name
          </label>
          <Input id={nameId} name="name" required maxLength={100} />
        </div>
        <fieldset>
          <legend className="mb-2 text-sm font-medium">Expires</legend>
          <ToggleGroup
            type="single"
            aria-label="Expires"
            value={days}
            onValueChange={(v) => v && setDays(v)}
          >
            {EXPIRES.map(([value, label]) => (
              <ToggleGroupItem key={value} value={value}>
                {label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </fieldset>
        <Button type="submit" variant="outline">
          Create key
        </Button>
      </form>
      {made && (
        <div role="status" className="space-y-2 rounded-md border p-3">
          <p className="text-sm font-medium">
            Copy the key now: it won't be shown again.
          </p>
          <code className="block break-all text-sm">{made}</code>
          <Button
            size="sm"
            variant="outline"
            onClick={() => navigator.clipboard.writeText(made)}
          >
            Copy
          </Button>
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <RevokeList
        items={keys}
        title={(k) => (
          <>
            {k.name} <code className="text-muted-foreground">{k.prefix}…</code>
          </>
        )}
        facts={(k) =>
          `Created ${dateTime(k.createdAt)} · Last used ${dateTime(k.lastUsedAt)} · ${
            k.expiresAt ? `Expires ${dateTime(k.expiresAt)}` : "Never expires"
          }`
        }
        onRevoke={(k) => act(() => client.revokeApiKey(k.id))}
      />
    </div>
  );
}

/** What the user can revoke (API keys, devices): each with its facts and Revoke. */
export function RevokeList<T extends { id: string; name: string }>({
  items,
  title = (item) => item.name,
  facts,
  onRevoke,
}: {
  items: T[] | undefined;
  title?: (item: T) => ReactNode;
  facts: (item: T) => string;
  onRevoke: (item: T) => void;
}) {
  if (!items?.length) return null;
  return (
    <ul className="divide-y rounded-md border">
      {items.map((item) => (
        <li
          key={item.id}
          className="flex items-start justify-between gap-3 p-3"
        >
          <div className="min-w-0 text-sm">
            <p className="font-medium break-words">{title(item)}</p>
            <p className="text-muted-foreground">{facts(item)}</p>
          </div>
          <Button
            size="sm"
            variant="outline"
            aria-label={`Revoke ${item.name}`}
            onClick={() => onRevoke(item)}
          >
            Revoke
          </Button>
        </li>
      ))}
    </ul>
  );
}
