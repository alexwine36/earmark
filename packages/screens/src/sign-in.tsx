import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import {
  type ComponentProps,
  type FormEvent,
  type ReactNode,
  useId,
  useState,
} from "react";
import type { DataClient } from "./client";

/** Signs in with a username and password; `onSignedIn` once the session is set. */
export function SignInScreen({
  client,
  onSignedIn,
}: {
  client: DataClient;
  onSignedIn: () => void;
}) {
  return (
    <AccountForm
      title="Sign in"
      submit="Sign in"
      onSubmit={(f) => client.signIn(f.username, f.password)}
      onDone={onSignedIn}
    >
      <Field name="username" label="Username" autoComplete="username" />
      <Field
        name="password"
        label="Password"
        type="password"
        autoComplete="current-password"
      />
    </AccountForm>
  );
}

/** The first run: the setup code from the server's log, and the first admin's account. */
export function SetupScreen({
  client,
  onDone,
}: {
  client: DataClient;
  onDone: () => void;
}) {
  return (
    <AccountForm
      title="Set up Earmark"
      intro="Enter the setup code from the server's log, then choose the admin's username and password."
      submit="Create admin"
      onSubmit={(f) => client.setup(f.code, f.username, f.password)}
      onDone={onDone}
    >
      <Field
        name="code"
        label="Setup code"
        autoComplete="off"
        placeholder="4F7K-9QXD"
      />
      <Field name="username" label="Username" autoComplete="username" />
      <Field
        name="password"
        label="Password"
        type="password"
        autoComplete="new-password"
        minLength={8}
        hint="At least 8 characters."
      />
    </AccountForm>
  );
}

type Fields = Record<"code" | "username" | "password", string>;

/** A form whose submit shows the server's message when it's refused. */
function AccountForm({
  title,
  intro,
  submit,
  onSubmit,
  onDone,
  children,
}: {
  title: string;
  intro?: string;
  submit: string;
  onSubmit: (fields: Fields) => Promise<unknown>;
  onDone: () => void;
  children: ReactNode;
}) {
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const send = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const data = new FormData(e.currentTarget);
    const field = (k: string) => String(data.get(k) ?? "");
    setBusy(true);
    setError(undefined);
    try {
      await onSubmit({
        code: field("code"),
        username: field("username"),
        password: field("password"),
      });
      onDone();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  };
  return (
    <main className="mx-auto flex min-h-dvh max-w-sm flex-col justify-center gap-6 p-5">
      <div className="space-y-2">
        <h1 className="text-2xl font-semibold">{title}</h1>
        {intro && <p className="text-muted-foreground">{intro}</p>}
      </div>
      <form className="space-y-4" onSubmit={send}>
        {children}
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <Button type="submit" size="lg" className="w-full" disabled={busy}>
          {submit}
        </Button>
      </form>
    </main>
  );
}

function Field({
  label,
  hint,
  ...input
}: {
  name: keyof Fields;
  label: string;
  hint?: string;
} & Omit<ComponentProps<"input">, "name">) {
  const id = useId();
  return (
    <div className="space-y-1.5">
      <label htmlFor={id} className="block text-sm font-medium">
        {label}
      </label>
      <Input
        id={id}
        required
        aria-describedby={hint ? `${id}-hint` : undefined}
        {...input}
      />
      {hint && (
        <p id={`${id}-hint`} className="text-sm text-muted-foreground">
          {hint}
        </p>
      )}
    </div>
  );
}
