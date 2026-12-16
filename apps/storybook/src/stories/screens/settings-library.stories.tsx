import {
  mockClient,
  mockDecisions,
  mockReader,
  mockSignedIn,
} from "@repo/screens/mock-client";
import { LibrarySettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const client = () => ({
  ...mockClient(),
  review: fn(async (id: string) => id),
});

const meta = {
  title: "Screens/Settings/Library",
  component: LibrarySettings,
  parameters: { layout: "fullscreen" },
  args: { client: client(), onBack: fn() },
} satisfies Meta<typeof LibrarySettings>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * Every book with how it was put together: a sure pair splits, any two books join, and each
 * decision undoes.
 */
export const Admin: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText("5 books")).toBeInTheDocument();
    const willows = canvas.getByRole("button", {
      name: /The Wind in the Willows/,
    });
    await expect(willows).toHaveTextContent("Paired by title and author");
    await userEvent.click(willows);
    await userEvent.selectOptions(
      canvas.getByRole("combobox", { name: "Join with" }),
      "Middlemarch · George Eliot",
    );
    await userEvent.click(canvas.getByRole("button", { name: "Join" }));
    await expect(args.client.review).toHaveBeenCalledWith("willows", "join", {
      seen: [],
      with: "middlemarch",
    });

    // Your decisions, newest first, each with Undo.
    const decisions = within(
      canvas.getByRole("region", { name: "Your decisions" }),
    );
    await expect(decisions.getByText("Kept apart")).toBeInTheDocument();
    await expect(
      decisions.getByText("over ebooks/Jane Austen/Emma (1).epub"),
    ).toBeInTheDocument();
    await userEvent.click(
      decisions.getAllByRole("button", { name: "Undo" })[0] as HTMLElement,
    );
    await expect(decisions.queryByText("Kept apart")).toBeNull();
    await expect(
      decisions.getAllByRole("button", { name: "Undo" }),
    ).toHaveLength(mockDecisions.length - 1);
  },
};

/** Opened from the library's Needs review chip: only those books, the copies split. */
export const NeedsReview: Story = {
  args: { review: true },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText("1 book")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: /Dracula/ }));
    await expect(
      canvas.getByText("titles differ: “Dracula” and “Dracula's Guest”"),
    ).toBeInTheDocument();
    await userEvent.click(
      canvas.getAllByRole("button", {
        name: "Not this book",
      })[1] as HTMLElement,
    );
    await expect(args.client.review).toHaveBeenCalledWith("dracula", "split", {
      seen: [
        "/books/ebooks/Bram Stoker/Dracula.epub",
        "/books/audiobooks/Bram Stoker/Dracula's Guest.m4b",
      ],
      key: "/books/audiobooks/Bram Stoker/Dracula's Guest.m4b",
    });
  },
};

/** A reader sees nothing here; the app sends them to Settings, and the server refuses. */
export const Reader: Story = {
  args: { client: mockSignedIn({ user: mockReader }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("heading", { name: "Library" }),
    ).toBeInTheDocument();
    await expect(canvas.queryByText(/books?$/)).toBeNull();
  },
};
