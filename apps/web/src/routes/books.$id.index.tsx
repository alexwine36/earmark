import { BookPage, opening } from "@repo/screens/book-page";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { httpClient } from "../api";
import { lastLibrary } from "../library-filter";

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

function Book() {
  const { id } = Route.useParams();
  const navigate = Route.useNavigate();
  return (
    <BookPage
      key={id}
      client={httpClient}
      server={location.host}
      bookId={id}
      onOpen={(mode, at) =>
        navigate({
          to: "/books/$id/read",
          params: { id },
          search: opening(mode, at),
        })
      }
      onBook={(to) =>
        navigate({ to: "/books/$id", params: { id: to }, replace: true })
      }
      onBack={() => navigate({ to: "/", search: { ...lastLibrary } })}
    />
  );
}
