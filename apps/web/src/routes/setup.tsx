import { SetupScreen } from "@repo/screens/sign-in";
import { createFileRoute } from "@tanstack/react-router";
import { failedSearch, httpClient, providerProps } from "../api";

export const Route = createFileRoute("/setup")({
  validateSearch: failedSearch,
  component: Setup,
});

function Setup() {
  // A full load: the root route then takes the new admin's settings.
  return (
    <SetupScreen
      client={httpClient}
      onDone={() => location.assign("/")}
      {...providerProps(Route.useSearch())}
    />
  );
}
