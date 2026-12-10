import { httpClient } from "@repo/screens/client";
import { LibraryScreen } from "@repo/screens/library";
import { createFileRoute } from "@tanstack/react-router";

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
          to: "/books/$id",
          params: { id },
          search: mode === "listen" ? { mode } : {},
        })
      }
    />
  );
}
