import { LibrarySettings } from "@repo/screens/settings";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../../api";

export const Route = createFileRoute("/settings/server_/library")({
  // `?review`: only the books that need review, as the library's Needs review chip opens it.
  validateSearch: (s: Record<string, unknown>): { review?: boolean } =>
    "review" in s ? { review: true } : {},
  component: Library,
});

function Library() {
  const navigate = Route.useNavigate();
  return (
    <LibrarySettings
      client={httpClient}
      server={location.host}
      review={Route.useSearch().review}
      onBack={() => navigate({ to: "/settings/server" })}
    />
  );
}
