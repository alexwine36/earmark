import {
  mockBooks,
  mockClient,
  mockDecisions,
  mockDuplicates,
  mockReader,
  mockSignedIn,
} from "@repo/screens/mock-client";
import { LibrarySettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";
import { failsOnce } from "./failing";
import { wide } from "./wide";

const client = () => ({
  ...mockClient(),
  review: fn(async (id: string) => id),
  process: fn(async () => {}),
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
    await expect(await canvas.findByText("8 books")).toBeInTheDocument();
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
      withSeen: [],
    });

    // Your decisions, one row per action, newest first: a join and its choice of copy
    // are one row with one Undo, which undoes both.
    const decisions = within(
      canvas.getByRole("region", { name: "Your decisions" }),
    );
    await expect(decisions.getByText("Not this book")).toBeInTheDocument();
    await expect(
      decisions.getAllByRole("button", { name: /^Undo/ }),
    ).toHaveLength(mockDecisions.length);
    await userEvent.click(
      decisions.getByRole("button", { name: /^Undo: Joined/ }),
    );
    await expect(
      decisions.queryByText("ebooks/Jane Austen/Emma (1).epub"),
    ).toBeNull();
    await expect(
      decisions.getAllByRole("button", { name: /^Undo/ }),
    ).toHaveLength(mockDecisions.length - 1);
  },
};

/** Any synced book syncs again, once the user confirms it starts over. */
export const SyncAgain: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: /The Wind in the Willows/ }),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Sync again" }));
    await expect(
      canvas.getByText(/keeps its current sync until the new run finishes/),
    ).toBeInTheDocument();
    await expect(args.client.process).not.toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("button", { name: "Sync again" }));
    await expect(args.client.process).toHaveBeenCalledWith("willows");
  },
};

/** A search that finds nothing says so, with no empty list. */
export const NoMatch: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.type(
      await canvas.findByRole("searchbox", { name: "Search the library" }),
      "zzz",
    );
    await expect(
      await canvas.findByText("No books match."),
    ).toBeInTheDocument();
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

/** Wide, beside the sidebar: a decision shows its book; its files wait under Files. */
export const Decisions: Story = {
  args: { client: mockClient([...mockBooks, mockDuplicates]) },
  decorators: [wide("/settings/server/library")],
  play: async ({ canvasElement }) => {
    await expect(
      within(within(canvasElement).getByRole("navigation", { name: "Sidebar" }))
        .getAllByRole("link", { name: "Library" })
        .map((a) => a.getAttribute("aria-current")),
    ).toEqual([null, "page"]);
    const decisions = within(
      await within(canvasElement).findByRole("region", {
        name: "Your decisions",
      }),
    );
    const join = decisions.getByText("Joined").parentElement as HTMLElement;
    const file = () =>
      within(join).getByText("ebooks/Jane Austen/Emma (1).epub");
    // The title, beside its cover (which, generated, says it too).
    await expect(within(join).getAllByText("Emma").at(-1)).toBeVisible();
    await expect(file()).not.toBeVisible();
    await userEvent.click(within(join).getByText("Files"));
    await expect(file()).toBeVisible();
    // A copy no book holds any more shows as its path.
    await expect(
      decisions.getByText("ebooks/Mary Shelley/Frankenstein.epub"),
    ).toBeVisible();
  },
};

/** A copy whose file is gone shows outside the fold, even when the other copy's book remains. */
export const DecisionWithLostCopy: Story = {
  args: {
    client: mockClient([
      ...mockBooks,
      {
        ...mockDuplicates,
        match: {
          ...mockDuplicates.match,
          sources: mockDuplicates.match.sources.slice(0, 1),
        },
      },
    ]),
  },
  play: async ({ canvasElement }) => {
    const join = within(
      await within(canvasElement).findByRole("region", {
        name: "Your decisions",
      }),
    ).getByText("Joined").parentElement as HTMLElement;
    await expect(
      within(join).getByText("ebooks/Jane Austen/Emma (1).epub"),
    ).toBeVisible();
    await expect(
      within(join).getByText("ebooks/Jane Austen/Emma.epub"),
    ).not.toBeVisible();
  },
};

/** Nothing to review: the page says so, rather than "No books match". */
export const NothingToReview: Story = {
  args: {
    review: true,
    client: mockClient(
      mockBooks.filter((b) => b.match.state !== "needsReview"),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("No books need review. Every book is matched."),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText(/^How the server put each book together/),
    ).toBeInTheDocument();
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

/** The library doesn't load: it says why and tries again on its own, after 2 s. */
export const LoadFailed: Story = {
  args: {
    client: failsOnce(
      () => Promise.reject(new Error("database is locked")),
      "listBooks",
      client(),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "The server ran into a problem",
    );
    await expect(
      await canvas.findByText("8 books", {}, { timeout: 4000 }),
    ).toBeInTheDocument();
  },
};
