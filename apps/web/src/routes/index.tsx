import { LibraryScreen } from "@repo/screens/library";
import { mockClient } from "@repo/screens/mock-client";
import { createFileRoute } from "@tanstack/react-router";

// shortcut: mock data until apps/server exists; swap for the HTTP client then.
const client = mockClient();

export const Route = createFileRoute("/")({
  component: () => <LibraryScreen client={client} />,
});
