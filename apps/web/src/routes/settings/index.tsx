import { type SettingsPage, SettingsScreen } from "@repo/screens/settings";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { httpClient } from "../../api";

/** Settings' old one-page anchors, and the page each section now has. */
const ANCHORS = new Map<string, SettingsPage>([
  ["appearance", "appearance"],
  ["account", "account"],
  ["api-keys", "account"],
  ["users", "server"],
  ["activity", "server"],
]);

export const Route = createFileRoute("/settings/")({
  beforeLoad: ({ location }) => {
    const page = ANCHORS.get(location.hash);
    if (page) throw redirect({ to: `/settings/${page}`, replace: true });
  },
  component: Settings,
});

function Settings() {
  const navigate = Route.useNavigate();
  return (
    <SettingsScreen
      client={httpClient}
      onBack={() => navigate({ to: "/" })}
      onOpen={(page) => navigate({ to: `/settings/${page}` })}
    />
  );
}
