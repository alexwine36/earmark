import { Button } from "@repo/ui/components/button";
import { Input } from "@repo/ui/components/input";
import {
  type ComponentProps,
  type FormEvent,
  type ReactNode,
  useEffect,
  useId,
  useState,
} from "react";
import { errorMessage, useAuth } from "./account";
import type { DataClient, OidcSignIn } from "./client";
import { inTheClear, serverHost } from "./pairing";

/** The server's shortest password. */
export const MIN_PASSWORD = 8;

/** The provider's own words are cut here: anyone can put them in a link to this page. */
const MAX_DETAIL = 200;

/**
 * What the sign-in page says when the server sends it back from the provider with
 * `?error=<code>` (docs/auth.md, Failure cases). `detail`, the provider's words, is shown
 * only where the message quotes the provider, as text.
 */
export function signInError(code: string, detail = "") {
  const quoted = detail.slice(0, MAX_DETAIL);
  switch (code) {
    case "oidc_state":
      return "The sign-in took too long or was started elsewhere. Try again.";
    case "oidc_provider":
      return "The sign-in provider can't be reached. Sign in with a password, or try later.";
    case "oidc_exchange":
      return `The sign-in provider refused the sign-in: ${quoted}`;
    case "oidc_token":
      return "The sign-in provider's answer couldn't be trusted. Ask an admin to check the server's log.";
    case "oidc_unverified_email":
      return "Your email isn't verified by the sign-in provider, so it can't be matched to an account. Ask an admin.";
    case "oidc_no_account":
      return "No account here matches your sign-in. Ask an admin to add you.";
    case "oidc_provider_error":
      return `The sign-in provider said: ${quoted}`;
    case "oidc_busy":
      return "Too many sign-ins are in progress. Try again in a minute.";
    case "disabled":
      return "This account is turned off. Ask an admin.";
    case "oidc_already_linked":
      return "That sign-in is already connected to another account.";
    case "oidc_has_link":
      return "This account is already connected to a sign-in provider.";
    case "signed_out":
      return "You were signed out before the provider answered. Sign in and connect again.";
    case "rate_limited":
      return "Too many tries. Wait 30 seconds and try again.";
    case "mobile_expired":
      return "The sign-in took too long. Start again in the app.";
    default:
      return "Signing in didn't work. Try again.";
  }
}

/**
 * Signs in with a username and password, or through the sign-in provider when the server
 * has one (`onProvider`); `onSignedIn` once the session is set. With auto-launch the
 * provider opens at once, unless `local` (the way back to the password form) or `error`
 * (it just came back from there).
 */
/** What both account screens take for the sign-in provider. */
type Provider = {
  client: DataClient;
  /** Goes to the provider (when the server has one). */
  onProvider: () => void;
  /** Why the provider's sign-in failed: the server's `?error=` and `?detail=`. */
  error?: { code: string; detail?: string };
};

/** The provider's button and the last failure's message, for `AccountForm`. */
function provider(
  oidc: OidcSignIn | null | undefined,
  { onProvider, error }: Provider,
) {
  return {
    error: error && signInError(error.code, error.detail),
    after: oidc && (
      <Button
        variant="outline"
        size="lg"
        className="w-full"
        onClick={onProvider}
      >
        {oidc.buttonText}
      </Button>
    ),
  };
}

export function SignInScreen({
  onSignedIn,
  local = false,
  mobile,
  ...props
}: Provider & {
  /** `appUrl`: for a sign-in the app started, where the browser goes back to it. */
  onSignedIn: (appUrl?: string) => void;
  local?: boolean;
  /** A sign-in the app started: its id. It signs the app in, not this browser. */
  mobile?: string;
}) {
  const { client, onProvider, error } = props;
  const oidc = useAuth(client)?.oidc;
  const [confirmed, setConfirmed] = useState(false);
  // Never for the app: the user says yes on this page first.
  const launch = oidc?.autoLaunch && !local && !error && !mobile;
  useEffect(() => {
    if (launch) onProvider();
  }, [launch, onProvider]);
  if (mobile && !confirmed)
    return (
      <ConfirmApp
        client={client}
        mobile={mobile}
        onYes={() => setConfirmed(true)}
      />
    );
  return (
    <AccountForm
      title="Sign in"
      intro={
        mobile &&
        "Sign in to use Earmark in the app. This browser stays signed out."
      }
      submit="Sign in"
      onSubmit={async (f) => {
        if (!mobile) await client.signIn(f("username"), f("password"));
        else
          return (
            await client.mobileSignIn(mobile, f("username"), f("password"))
          ).url;
      }}
      onDone={onSignedIn}
      {...provider(oidc, props)}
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

/**
 * Before a sign-in the app started: anyone can start one and send its link, so the page
 * names the device the app gave and asks whether to go on. Continue lets this browser finish
 * it; Cancel leaves it.
 */
function ConfirmApp({
  client,
  mobile,
  onYes,
}: {
  client: DataClient;
  mobile: string;
  onYes: () => void;
}) {
  const [device, setDevice] = useState<string>();
  const [gone, setGone] = useState<string>();
  const [cancelled, setCancelled] = useState(false);
  useEffect(() => {
    client.mobilePending(mobile).then(
      (p) => setDevice(p.device),
      (e) => setGone(errorMessage(e)),
    );
  }, [client, mobile]);
  if (cancelled)
    return (
      <Page
        title="Not signed in"
        intro="The app stays signed out. You can close this page."
      />
    );
  return (
    <AccountForm
      title={
        device
          ? `Sign in the Earmark app on ${device}?`
          : "Sign in the Earmark app?"
      }
      intro={
        gone ??
        "Only continue if you just started signing in on this device. Anyone can start a sign-in and send you its link, and name the device anything."
      }
      submit="Continue"
      onSubmit={() => client.confirmMobile(mobile)}
      onDone={onYes}
      after={
        <Button variant="ghost" size="lg" onClick={() => setCancelled(true)}>
          Cancel
        </Button>
      }
    />
  );
}

/**
 * The first run: the setup code from the server's log, and the first admin's account; or,
 * with a sign-in provider, a member of its admin group signs in there.
 */
export function SetupScreen({
  onDone,
  ...props
}: Provider & {
  onDone: () => void;
}) {
  const { client } = props;
  const oidc = useAuth(client)?.oidc;
  return (
    <AccountForm
      title="Set up Earmark"
      intro="Enter the setup code from the server's log, then choose the admin's username and password."
      submit="Create admin"
      onSubmit={(f) => client.setup(f("code"), f("username"), f("password"))}
      onDone={onDone}
      {...provider(oidc, props)}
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
        minLength={MIN_PASSWORD}
        hint="At least 8 characters."
      />
    </AccountForm>
  );
}

/**
 * The mobile app's first run: scan the QR code from Settings › Devices › Connect a phone,
 * or sign in with the browser at the server's address. `error`: why the last try failed.
 */
export function ConnectScreen({
  onScan,
  onBrowser,
  error,
}: {
  onScan: () => void;
  onBrowser: (server: string) => Promise<unknown>;
  error?: string;
}) {
  const [server, setServer] = useState("");
  return (
    <AccountForm
      title="Connect to the server"
      intro="On a computer, open Earmark's Settings › Devices › Connect a phone, and scan the code."
      submit="Sign in with the browser"
      error={error}
      onSubmit={(f) => onBrowser(f("server"))}
    >
      <Button type="button" size="lg" className="w-full" onClick={onScan}>
        Scan QR code
      </Button>
      <p className="pt-2 text-sm text-muted-foreground">
        Or sign in with the browser:
      </p>
      <Field
        name="server"
        label="Server address"
        type="url"
        inputMode="url"
        autoComplete="url"
        autoCapitalize="none"
        placeholder="https://earmark.example.com"
        value={server}
        onChange={(e) => setServer(e.target.value)}
      />
      <InTheClear server={server} />
    </AccountForm>
  );
}

/**
 * Before the app keeps tokens for `server`: "Connect to <server> as <user>?". The host is
 * what to check, so it stands alone, in the ASCII form the DNS sees (no look-alike script).
 */
export function ConfirmConnect({
  server,
  username,
  onConnect,
  onCancel,
}: {
  server: string;
  username: string;
  onConnect: () => Promise<unknown>;
  onCancel: () => void;
}) {
  return (
    <AccountForm
      title="Connect to this server?"
      submit="Connect"
      onSubmit={onConnect}
      after={
        <Button variant="ghost" className="w-full" onClick={onCancel}>
          Cancel
        </Button>
      }
    >
      <p className="text-2xl font-semibold break-all">
        {serverHost(server) ?? server}
      </p>
      <p className="text-muted-foreground">as {username}</p>
      <InTheClear server={server} />
    </AccountForm>
  );
}

/** The warning for a plain `http://` server past the home network. */
function InTheClear({ server }: { server: string }) {
  if (!inTheClear(server)) return null;
  return (
    <p className="text-sm text-destructive">
      This address starts with http://, so your sign-in would cross the internet
      unencrypted. Use the server's https:// address if it has one.
    </p>
  );
}

/** A form whose submit shows the server's message when it's refused; `onDone` gets what
 * `onSubmit` answered. */
function AccountForm<T>({
  title,
  intro,
  submit,
  onSubmit,
  onDone,
  error: shown,
  after,
  children,
}: {
  title: string;
  intro?: string;
  submit: string;
  /** `field(name)`: what the form's field `name` holds. */
  onSubmit: (field: (name: string) => string) => Promise<T>;
  onDone?: (answer: T) => void;
  /** Shown until the form is sent; a new one shows again. */
  error?: string;
  /** Below the form: another way in. */
  after?: ReactNode;
  children?: ReactNode;
}) {
  const [error, setError] = useState(shown);
  useEffect(() => setError(shown), [shown]);
  const [busy, setBusy] = useState(false);
  const send = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    const data = new FormData(e.currentTarget);
    const field = (k: string) => String(data.get(k) ?? "");
    setBusy(true);
    setError(undefined);
    try {
      const answer = await onSubmit(field);
      // Without `onDone` the screen stays (the browser opened): it can be sent again.
      if (onDone) onDone(answer);
      else setBusy(false);
    } catch (err) {
      setError(errorMessage(err));
      setBusy(false);
    }
  };
  return (
    <Page title={title} intro={intro}>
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
      {after}
    </Page>
  );
}

/** The account pages' frame: a title, a line under it, and what follows. */
function Page({
  title,
  intro,
  children,
}: {
  title: string;
  intro?: string;
  children?: ReactNode;
}) {
  return (
    <main className="mx-auto flex min-h-[calc(100dvh-env(safe-area-inset-top)-env(safe-area-inset-bottom))] max-w-sm flex-col justify-center gap-6 p-5">
      <div className="space-y-2">
        <h1 className="text-2xl font-semibold break-words">{title}</h1>
        {intro && <p className="text-muted-foreground">{intro}</p>}
      </div>
      {children}
    </main>
  );
}

/** A labelled input, required unless it says not. */
export function Field({
  label,
  hint,
  ...input
}: {
  name: string;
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
