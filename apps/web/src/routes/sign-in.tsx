import { safeNext } from "@repo/screens/account";
import { SignInScreen } from "@repo/screens/sign-in";
import { createFileRoute } from "@tanstack/react-router";
import { failedSearch, httpClient, providerProps } from "../api";

export const Route = createFileRoute("/sign-in")({
  validateSearch: (s: Record<string, unknown>) => ({
    ...failedSearch(s),
    next: typeof s.next === "string" ? s.next : undefined,
    // `?local`: the password form, without auto-launching the provider.
    local: "local" in s || undefined,
    // A sign-in the app started (/api/auth/mobile/start): its id.
    mobile: typeof s.mobile === "string" ? s.mobile : undefined,
  }),
  component: SignIn,
});

function SignIn() {
  const search = Route.useSearch();
  const to = safeNext(search.next);
  return (
    <SignInScreen
      client={httpClient}
      // A full load: the root route then takes the user's settings.
      onSignedIn={(appUrl) => location.assign(appUrl ?? to)}
      {...providerProps(search, to, search.mobile)}
      local={search.local}
      mobile={search.mobile}
    />
  );
}
