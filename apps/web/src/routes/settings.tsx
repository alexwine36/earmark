import { SettingsScreen } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
import { failedSearch, failure, httpClient } from "../api";

export const Route = createFileRoute("/settings")({
  validateSearch: failedSearch,
  component: Settings,
});

function Settings() {
  const navigate = Route.useNavigate();
  const search = Route.useSearch();
  return (
    <SettingsScreen
      client={httpClient}
      onConnect={() => location.assign("/api/me/oidc/connect")}
      error={failure(search)}
      onBack={() => navigate({ to: "/" })}
      onSignedOut={(logoutUrl) =>
        location.assign(logoutUrl ?? "/sign-in?local")
      }
    />
  );
}
