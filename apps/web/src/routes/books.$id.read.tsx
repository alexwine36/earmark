import { BookScreen } from "@repo/screens/book";
import { createFileRoute } from "@tanstack/react-router";
import { createPlayer, httpClient } from "../api";

export const Route = createFileRoute("/books/$id/read")({
  validateSearch: (s: Record<string, unknown>): { mode?: "listen" } =>
    s.mode === "listen" ? { mode: "listen" } : {},
  component: Book,
});

function Book() {
  const { id } = Route.useParams();
  const { mode } = Route.useSearch();
  const navigate = Route.useNavigate();
  return (
    <BookScreen
      key={id}
      client={httpClient}
      createPlayer={createPlayer}
      bookId={id}
      mode={mode}
      onBack={() => navigate({ to: "/books/$id", params: { id } })}
    />
  );
}
