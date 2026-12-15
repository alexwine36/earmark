import { SettingsScreen } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/settings")({
  component: Settings,
});

function Settings() {
  const navigate = Route.useNavigate();
  return (
    <SettingsScreen
      client={httpClient}
      onBack={() => navigate({ to: "/" })}
      onSignedOut={(logoutUrl) =>
        location.assign(logoutUrl ?? "/sign-in?local")
      }
    />
  );
}
