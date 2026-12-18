import { JobsSettings } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../../api";

export const Route = createFileRoute("/settings/server_/jobs")({
  component: Jobs,
});

function Jobs() {
  const navigate = Route.useNavigate();
  return (
    <JobsSettings
      client={httpClient}
      server={location.host}
      onBack={() => navigate({ to: "/settings/server" })}
      onBook={(id) => navigate({ to: "/books/$id", params: { id } })}
    />
  );
}
