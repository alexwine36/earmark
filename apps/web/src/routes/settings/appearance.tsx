import { AppearanceSettings } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/settings/appearance")({
  component: Appearance,
});

function Appearance() {
  const navigate = Route.useNavigate();
  return <AppearanceSettings onBack={() => navigate({ to: "/settings" })} />;
}
