import { BookScreen } from "@repo/screens/book";
import { createFileRoute } from "@tanstack/react-router";
import { createPlayer, httpClient } from "../api";

type Search = {
  mode?: "listen";
  /** Opens at this block: a chapter's start. */
  block?: string;
  /** Opens at this audio time: an audiobook chapter's start. */
  ms?: number;
};

/** The search once the book has opened where it said: the mode stays, the place goes. */
export const spent = ({ mode }: Search): Search => (mode ? { mode } : {});

export const Route = createFileRoute("/books/$id/read")({
  validateSearch: (s: Record<string, unknown>): Search => ({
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
