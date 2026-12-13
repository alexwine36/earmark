import { BookPage } from "@repo/screens/book-page";
import { createFileRoute } from "@tanstack/react-router";
import { httpClient } from "../api";

export const Route = createFileRoute("/books/$id/")({
  component: Book,
});

function Book() {
  const { id } = Route.useParams();
  const navigate = Route.useNavigate();
  return (
    <BookPage
      key={id}
      client={httpClient}
      bookId={id}
      onOpen={(mode) =>
        navigate({
          to: "/books/$id/read",
          params: { id },
          search: mode === "listen" ? { mode } : {},
        })
      }
      onBack={() => navigate({ to: "/" })}
    />
  );
}
