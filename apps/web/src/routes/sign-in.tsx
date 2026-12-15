import { safeNext } from "@repo/screens/account";
import { SignInScreen } from "@repo/screens/sign-in";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

type Search = { next?: string; error?: string; detail?: string; local?: true };

const text = (v: unknown) => (typeof v === "string" ? v : undefined);

export const Route = createFileRoute("/sign-in")({
  validateSearch: (s: Record<string, unknown>): Search => ({
    next: text(s.next),
    error: text(s.error),
    detail: text(s.detail),
    // `?local`: the password form, without auto-launching the provider.
    local: "local" in s || undefined,
  }),
  component: SignIn,
});

function SignIn() {
  const { next, error, detail, local } = Route.useSearch();
  const to = safeNext(next);
  return (
    <SignInScreen
      client={httpClient}
      // A full load: the root route then takes the user's settings.
      onSignedIn={() => location.assign(to)}
      onProvider={() =>
        location.assign(`/api/auth/oidc/start?next=${encodeURIComponent(to)}`)
      }
      error={error ? { code: error, detail } : undefined}
      local={local}
    />
  );
}
