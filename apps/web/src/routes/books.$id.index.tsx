import { BookPage, type OpenAt } from "@repo/screens/book-page";
import type { Mode } from "@repo/screens/client";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/books/$id/")({
  // Links from before the book page (/books/:id was the reader) keep opening the player.
  validateSearch: (s: Record<string, unknown>): { mode?: "listen" } =>
    s.mode === "listen" ? { mode: "listen" } : {},
  beforeLoad: ({ params, search }) => {
    if (search.mode === "listen")
      throw redirect({ to: "/books/$id/read", params, search });
  },
  component: Book,
});

/** The reader route's search for opening in `mode`, at `at` if given. */
export const openSearch = (mode: Mode, at?: OpenAt) => ({
  ...(mode === "listen" && { mode }),
  ...at,
});

function Book() {
  const { id } = Route.useParams();
  const navigate = Route.useNavigate();
  return (
    <BookPage
      key={id}
      client={httpClient}
      bookId={id}
      onOpen={(mode, at) =>
        navigate({
          to: "/books/$id/read",
          params: { id },
          search: openSearch(mode, at),
        })
      }
      onBook={(to) =>
        navigate({ to: "/books/$id", params: { id: to }, replace: true })
      }
      onBack={() => navigate({ to: "/" })}
    />
  );
}
