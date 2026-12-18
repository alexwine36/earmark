import { BookScreen } from "@repo/screens/book";
import { type Opening, spent } from "@repo/screens/book-page";
import { createFileRoute } from "@tanstack/react-router";
import { createPlayer, httpClient } from "../api";

export const Route = createFileRoute("/books/$id/read")({
  validateSearch: (s: Record<string, unknown>): Opening => ({
    ...(s.mode === "listen" && { mode: "listen" }),
    ...(typeof s.block === "string" && { block: s.block }),
    ...(typeof s.ms === "number" && s.ms >= 0 && { ms: s.ms }),
  }),
  component: Book,
});

function Book() {
  const { id } = Route.useParams();
  const { mode, block, ms } = Route.useSearch();
  const navigate = Route.useNavigate();
  return (
    <BookScreen
      key={id}
      client={httpClient}
      server={location.host}
      createPlayer={createPlayer}
      bookId={id}
      mode={mode}
      block={block}
      ms={ms}
      // Applied: off the URL, so a reload or Back opens at the saved position instead.
      onOpened={() => navigate({ search: spent, replace: true })}
      onBack={() => navigate({ to: "/books/$id", params: { id } })}
    />
  );
}
