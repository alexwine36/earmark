import { AccountSettings } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
import { failedSearch, failure, httpClient } from "../../api";

export const Route = createFileRoute("/settings/account")({
  validateSearch: failedSearch,
  component: Account,
});

function Account() {
  const navigate = Route.useNavigate();
  const search = Route.useSearch();
  return (
    <AccountSettings
      client={httpClient}
      onConnect={() => location.assign("/api/me/oidc/connect")}
      error={failure(search)}
      onBack={() => navigate({ to: "/settings" })}
      onSignedOut={(logoutUrl) =>
        location.assign(logoutUrl ?? "/sign-in?local")
      }
    />
  );
}
