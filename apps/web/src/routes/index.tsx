import { LibraryScreen } from "@repo/screens/library";
import { FILTERS, type Filter } from "@repo/screens/library-state";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/")({
  // `?filter=reading`: the chip that's on, which the wide screens' sidebar links to.
  validateSearch: (s: Record<string, unknown>): { filter?: Filter } =>
    typeof s.filter === "string" && Object.hasOwn(FILTERS, s.filter)
      ? { filter: s.filter as Filter }
      : {},
  component: Library,
});

function Library() {
  const navigate = Route.useNavigate();
  return (
    <LibraryScreen
      filter={Route.useSearch().filter ?? ""}
      onFilter={(filter) =>
        navigate({ search: filter ? { filter } : {}, replace: true })
      }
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
