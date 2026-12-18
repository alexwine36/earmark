import { ServerSettings } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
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
      onLibrary={() => navigate({ to: "/settings/server/library" })}
      onJobs={() => navigate({ to: "/settings/server/jobs" })}
    />
  );
}
