import { safeNext } from "@repo/screens/account";
import { SignInScreen } from "@repo/screens/sign-in";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/sign-in")({
  validateSearch: (s: Record<string, unknown>): { next?: string } =>
    typeof s.next === "string" ? { next: s.next } : {},
  component: SignIn,
});

function SignIn() {
  const { next } = Route.useSearch();
  return (
    <SignInScreen
      client={httpClient}
      // A full load: the root route then takes the user's settings.
      onSignedIn={() => location.assign(safeNext(next))}
    />
  );
}
