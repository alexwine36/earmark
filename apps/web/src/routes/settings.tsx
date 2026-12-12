import { SettingsScreen } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/settings")({
  component: Settings,
});

function Settings() {
  const navigate = Route.useNavigate();
  return <SettingsScreen onBack={() => navigate({ to: "/" })} />;
}
