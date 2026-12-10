import { BookScreen } from "@repo/screens/book";
import { httpClient } from "@repo/screens/client";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/books/$id")({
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
      bookId={id}
      mode={mode}
      onBack={() => navigate({ to: "/" })}
    />
  );
}
