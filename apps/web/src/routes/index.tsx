import { LibraryScreen } from "@repo/screens/library";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/")({
  component: Library,
});

function Library() {
  const navigate = Route.useNavigate();
  return (
    <LibraryScreen
      client={httpClient}
      onOpen={(id, mode) =>
        navigate({
          to: "/books/$id/read",
          params: { id },
          search: mode === "listen" ? { mode } : {},
        })
      }
      onBook={(id) => navigate({ to: "/books/$id", params: { id } })}
      onSettings={() => navigate({ to: "/settings" })}
      onReview={() =>
        navigate({ to: "/settings/server/library", search: { review: true } })
      }
    />
  );
}
