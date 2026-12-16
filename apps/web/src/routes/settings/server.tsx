import { ServerSettings } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
import { useCallback } from "react";
import { httpClient } from "../../api";

export const Route = createFileRoute("/settings/server")({
  component: Server,
});

function Server() {
  const navigate = Route.useNavigate();
  return (
    <ServerSettings
      client={httpClient}
      onBack={() => navigate({ to: "/settings" })}
      // Replaced, so going back doesn't land here again.
      onRefused={useCallback(
        () => navigate({ to: "/settings", replace: true }),
        [navigate],
      )}
    />
  );
}
