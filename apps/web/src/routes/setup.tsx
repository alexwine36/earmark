import { SetupScreen } from "@repo/screens/sign-in";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/setup")({
  component: Setup,
});

function Setup() {
  // A full load: the root route then takes the new admin's settings.
  return (
    <SetupScreen client={httpClient} onDone={() => location.assign("/")} />
  );
}
