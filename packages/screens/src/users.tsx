import type { AdminUser, NewUser, Role } from "@repo/bindings";
import { Button } from "@repo/ui/components/button";
import { ToggleGroup, ToggleGroupItem } from "@repo/ui/components/toggle-group";
import { type FormEvent, useCallback, useState } from "react";
import { dateTime, useAct, useLoaded } from "./account";
import type { DataClient } from "./client";
import { Field, MIN_PASSWORD } from "./sign-in";

type Act = ReturnType<typeof useAct>[0];

/**
 * Settings › Server › Users, for admins: every account, what can be done to it, a form to add one,
 * and the URIs to register at the sign-in provider. The server keeps the last admin.
 */
export function Users({ client }: { client: DataClient }) {
  const [data, reload] = useLoaded(useCallback(() => client.users(), [client]));
  const [act, error] = useAct(reload);
  return (
    <div className="space-y-4">
      {data?.oidc && (
        <div className="space-y-1 text-sm">
          <p className="text-muted-foreground">
            Register these at the sign-in provider:
          </p>
          <p>
            Redirect URI <code className="break-all">{data.oidc.redirect}</code>
          </p>
          <p>
            Post-logout URI{" "}
            <code className="break-all">{data.oidc.afterLogout}</code>
          </p>
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <ul className="divide-y rounded-md border">
        {data?.users.map((u) => (
          <UserRow key={u.id} user={u} client={client} act={act} />
        ))}
      </ul>
      <NewUserForm onAdd={(user) => act(() => client.createUser(user))} />
    </div>
  );
}

function UserRow({
  user: u,
  client,
  act,
}: {
  user: AdminUser;
  client: DataClient;
  act: Act;
}) {
  const [password, setPassword] = useState(false);
  // What waits for a second click: deleting the user, or signing out their devices.
  const [confirming, setConfirming] = useState<"delete" | "devices">();
  const change = (role: Role | null, disabled: boolean | null) =>
    act(() => client.changeUser(u.id, { role, disabled }));
  const setNew = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const next = String(new FormData(e.currentTarget).get("password"));
    act(async () => {
      await client.setPassword(u.id, next);
      setPassword(false);
    });
  };
  const facts = [
    u.role === "admin" ? "Admin" : "Reader",
    u.disabled && "Turned off",
    !u.hasPassword && "No password",
    u.oidcLinked && "Provider connected",
  ].filter(Boolean);
  return (
    <li className="space-y-2 p-3">
      <div className="text-sm">
        <p className="font-medium">{u.username}</p>
        <p className="text-muted-foreground">
          {facts.join(" · ")} · Last sign-in {dateTime(u.lastLoginAt)}
        </p>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="outline"
          onClick={() => change(u.role === "admin" ? "user" : "admin", null)}
        >
          {u.role === "admin" ? "Make reader" : "Make admin"}
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => change(null, !u.disabled)}
        >
          {u.disabled ? "Turn on" : "Turn off"}
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => setPassword(!password)}
        >
          Set password
        </Button>
        {u.oidcLinked && (
          <Button
            size="sm"
            variant="outline"
            onClick={() => act(() => client.unlinkOidc(u.id))}
          >
            Unlink provider
          </Button>
        )}
        {u.devices > 0 &&
          (confirming === "devices" ? (
            <Button
              size="sm"
              variant="destructive"
              onClick={() => act(() => client.revokeDevices(u.id))}
            >
              Sign {u.username} out of the app on{" "}
              {u.devices === 1 ? "1 device" : `all ${u.devices} devices`}
            </Button>
          ) : (
            <Button
              size="sm"
              variant="outline"
              onClick={() => setConfirming("devices")}
            >
              Sign out {u.devices === 1 ? "1 device" : `${u.devices} devices`}
            </Button>
          ))}
        {confirming === "delete" ? (
          <Button
            size="sm"
            variant="destructive"
            onClick={() => act(() => client.deleteUser(u.id))}
          >
            Delete {u.username} and their reading positions
          </Button>
        ) : (
          <Button
            size="sm"
            variant="outline"
            onClick={() => setConfirming("delete")}
          >
            Delete
          </Button>
        )}
      </div>
      {password && (
        <form className="flex items-end gap-2" onSubmit={setNew}>
          <div className="flex-1">
            <Field
              name="password"
              label={`New password for ${u.username}`}
              type="password"
              autoComplete="new-password"
              minLength={MIN_PASSWORD}
            />
          </div>
          <Button type="submit" variant="outline">
            Save
          </Button>
        </form>
      )}
    </li>
  );
}

function NewUserForm({ onAdd }: { onAdd: (user: NewUser) => Promise<void> }) {
  const [role, setRole] = useState<Role>("user");
  const add = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const form = e.currentTarget;
    const data = new FormData(form);
    const field = (k: string) => String(data.get(k) ?? "") || null;
    onAdd({
      username: field("username") ?? "",
      email: field("email"),
      password: field("password"),
      role,
    }).then(() => form.reset());
  };
  return (
    <form className="space-y-3" onSubmit={add} aria-label="Add a user">
      <h3 className="font-semibold">Add a user</h3>
      <Field name="username" label="Username" autoComplete="off" />
      <Field
        name="email"
        label="Email"
        type="email"
        required={false}
        hint="Optional: matches their sign-in at the provider."
      />
      <Field
        name="password"
        label="Password"
        type="password"
        autoComplete="new-password"
        minLength={MIN_PASSWORD}
        required={false}
        hint="Optional: without one, they sign in only through the provider."
      />
      <fieldset>
        <legend className="mb-2 text-sm font-medium">Role</legend>
        <ToggleGroup
          type="single"
          aria-label="Role"
          value={role}
          onValueChange={(v) => v && setRole(v as Role)}
        >
          <ToggleGroupItem value="user">Reader</ToggleGroupItem>
          <ToggleGroupItem value="admin">Admin</ToggleGroupItem>
        </ToggleGroup>
      </fieldset>
      <Button type="submit" variant="outline">
        Add user
      </Button>
    </form>
  );
}

/** What each audit event says. */
const EVENTS: Record<string, string> = {
  sign_in: "signed in",
  sign_in_failed: "failed to sign in",
  sign_out: "signed out",
  key_created: "created an API key",
  key_revoked: "revoked an API key",
  pair_code_created: "showed a code to connect a phone",
  device_paired: "connected a phone",
  oidc_linked: "connected the provider",
  oidc_link_failed: "failed to connect the provider",
  oidc_unlinked: "unlinked the provider from",
  user_created: "added",
  user_deleted: "deleted",
  user_disabled: "turned off",
  user_enabled: "turned on",
  role_changed: "changed the role of",
  password_reset: "set the password of",
};

/** Settings › Server › Activity, for admins: the audit log, newest first. */
export function Activity({ client }: { client: DataClient }) {
  const [log] = useLoaded(useCallback(() => client.auditLog(), [client]));
  return (
    <ul className="max-h-96 divide-y overflow-auto rounded-md border text-sm">
      {log?.map((e, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: rows have no id, and never reorder.
        <li key={i} className="p-3">
          <p>
            <span className="font-medium">{e.username ?? "Someone"}</span>{" "}
            {EVENTS[e.event] ?? e.event}
            {e.detail && `: ${e.detail}`}
          </p>
          <p className="text-muted-foreground">
            {dateTime(e.at)}
            {e.ip && ` · ${e.ip}`}
          </p>
        </li>
      ))}
    </ul>
  );
}
