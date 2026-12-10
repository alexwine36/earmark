import { LibraryScreen } from "@repo/screens/library";
import { mockClient } from "@repo/screens/mock-client";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "Screens/Library",
  component: LibraryScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onOpen: fn() },
} satisfies Meta<typeof LibraryScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Typical: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Readable · sync 41%"),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText("Waiting for the audiobook"),
    ).toBeInTheDocument();
    await expect(canvas.getByText("Wanted")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Listen" }));
    await expect(args.onOpen).toHaveBeenCalledWith("willows", "listen");
    await userEvent.click(canvas.getByRole("button", { name: /Middlemarch/ }));
    await expect(args.onOpen).toHaveBeenCalledWith("middlemarch", "read");
  },
};

export const EmptyFirstRun: Story = { args: { client: mockClient([]) } };

/** Before the first sync finishes, an empty library isn't "empty" yet. */
export const SyncingFirstTime: Story = {
  args: {
    client: mockClient([], undefined, {
      lastSyncAt: null,
      lastSuccessAt: null,
      lastError: null,
    }),
  },
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByRole("status"),
    ).toHaveTextContent("Syncing your library…");
  },
};

/** Chaptarr unreachable: say so instead of "Your library is empty". */
export const SyncFailed: Story = {
  args: {
    client: mockClient([], undefined, {
      lastSyncAt: 1,
      lastSuccessAt: null,
      lastError:
        "error sending request for url (http://chaptarr:8789/api/v1/rootfolder)",
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "The server couldn't sync the library from Chaptarr",
    );
    await expect(canvas.queryByText("Your library is empty.")).toBeNull();
  },
};

export const LoadFailed: Story = {
  args: {
    client: {
      ...mockClient(),
      listBooks: () => Promise.reject(new Error("server offline")),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "server offline",
    );
  },
};
