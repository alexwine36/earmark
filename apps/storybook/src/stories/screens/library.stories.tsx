import { APPEARANCE_KEY, type Appearance } from "@repo/screens/appearance";
import { LibraryScreen } from "@repo/screens/library";
import { mockBooks, mockClient } from "@repo/screens/mock-client";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

/** Stores the Library size for one story. */
const sized = (librarySize: Appearance["librarySize"]) => () => {
  localStorage.setItem(APPEARANCE_KEY, JSON.stringify({ librarySize }));
  return () => localStorage.removeItem(APPEARANCE_KEY);
};

const meta = {
  title: "Screens/Library",
  component: LibraryScreen,
  parameters: { layout: "fullscreen" },
  args: {
    client: mockClient(),
    onOpen: fn(),
    onBook: fn(),
    onSettings: fn(),
  },
  beforeEach: sized("compact"),
} satisfies Meta<typeof LibraryScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Three covers per row, under the Continue book's tinted header. */
export const Compact: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const cont = within(
      await canvas.findByRole("region", { name: "Continue" }),
    );
    // The book opened last, not the first in the list.
    await expect(cont.getByText("The Wind in the Willows")).toBeInTheDocument();
    await userEvent.click(cont.getByRole("button", { name: "Listen" }));
    await expect(args.onOpen).toHaveBeenCalledWith("willows", "listen");
    await userEvent.click(canvas.getByRole("button", { name: /^Middlemarch/ }));
    await expect(args.onBook).toHaveBeenCalledWith("middlemarch");
    await expect(canvas.getByText("5 books")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("radio", { name: "Needs review" }));
    await expect(canvas.getByText("1 book")).toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: /Dracula.*Needs review/ }),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("radio", { name: "Audiobook" }));
    await expect(canvas.getByText("4 books")).toBeInTheDocument();
  },
};

/** Two per row, with the 5 px progress bar. */
export const Large: Story = { beforeEach: sized("large") };

/** Rows with a status line. */
export const List: Story = {
  beforeEach: sized("list"),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Readable · sync 41%"),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText("Imported · Needs review"),
    ).toBeInTheDocument();
  },
};

export const Dark: Story = { globals: { theme: "dark" } };

/** Nothing opened yet: no Continue, and the header stays moss. */
export const NothingOpened: Story = {
  args: {
    client: mockClient(
      mockBooks.map((b) => ({ ...b, openedAt: null, mode: null })),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("5 books");
    await expect(canvas.queryByRole("region", { name: "Continue" })).toBeNull();
    await userEvent.click(canvas.getByRole("radio", { name: "Reading" }));
    await expect(
      canvas.getByText("You aren't partway through any book."),
    ).toBeInTheDocument();
  },
};

/** Settings stays reachable while the library is empty, loading or failing. */
export const EmptyFirstRun: Story = {
  args: { client: mockClient([]) },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Your library is empty.");
    await userEvent.click(canvas.getByRole("button", { name: "Settings" }));
    await expect(args.onSettings).toHaveBeenCalled();
  },
};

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

export const Loading: Story = {
  args: {
    client: { ...mockClient(), listBooks: () => new Promise(() => {}) },
  },
  play: async ({ canvasElement }) => {
    await expect(
      within(canvasElement).getByRole("button", { name: "Settings" }),
    ).toBeInTheDocument();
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
    await expect(
      canvas.getByRole("button", { name: "Settings" }),
    ).toBeInTheDocument();
  },
};
