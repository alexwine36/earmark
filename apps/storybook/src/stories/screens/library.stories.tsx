import { LibraryScreen } from "@repo/screens/library";
import { mockClient } from "@repo/screens/mock-client";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "Screens/Library",
  component: LibraryScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onOpen: fn(), onSettings: fn() },
} satisfies Meta<typeof LibraryScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Typical: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Readable · sync 41%"),
    ).toBeInTheDocument();
    await expect(canvas.getByText("Ebook")).toBeInTheDocument();
    await expect(
      canvas.getByText("Imported · Needs review"),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Listen" }));
    await expect(args.onOpen).toHaveBeenCalledWith("willows", "listen");
    await userEvent.click(canvas.getByRole("button", { name: /Middlemarch/ }));
    await expect(args.onOpen).toHaveBeenCalledWith("middlemarch", "read");
  },
};

export const EmptyFirstRun: Story = { args: { client: mockClient([]) } };

/** Before the first scan finishes, an empty library isn't "empty" yet. */
export const ScanningFirstTime: Story = {
  args: {
    client: mockClient([], undefined, {
      lastScanAt: null,
      lastSuccessAt: null,
      lastError: null,
    }),
  },
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByRole("status"),
    ).toHaveTextContent("Scanning your library…");
  },
};

/** A library folder unreadable: say so instead of "Your library is empty". */
export const ScanFailed: Story = {
  args: {
    client: mockClient([], undefined, {
      lastScanAt: 1,
      lastSuccessAt: null,
      lastError: "/books (in LIBRARY_DIRS) isn't a readable folder",
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "The server couldn't read the library folders",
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
