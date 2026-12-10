import { httpClient } from "@repo/screens/client";
import { LibraryScreen } from "@repo/screens/library";
import { createFileRoute } from "@tanstack/react-router";

export const Route = createFileRoute("/")({
  component: () => <LibraryScreen client={httpClient} />,
});
