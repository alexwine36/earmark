import { BookPage } from "@repo/screens/book-page";
import type { BookDetail, LibraryBook } from "@repo/screens/client";
import {
  type MockBook,
  mockBook,
  mockBooks,
  mockClient,
  mockDuplicates,
} from "@repo/screens/mock-client";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

/** The fixture book, as `b`; `opened`: read up to block 2. Unopened, it's not synced either. */
const as = (b: Partial<BookDetail>, opened = true): MockBook => ({
  ...mockBook,
  detail: { ...mockBook.detail, cover: null, tint: null, ...b },
  map: opened ? mockBook.map : null,
  position: opened
    ? {
        blockId: mockBook.content[2]?.id ?? "",
        ms: mockBook.map?.blocks[2]?.startMs ?? 0,
        mode: "read",
        updatedAt: 1,
      }
    : null,
});

const meta = {
  title: "Screens/Book page",
  component: BookPage,
  parameters: { layout: "fullscreen" },
  args: {
    client: mockClient(
      undefined,
      as({ cover: mockBook.detail.cover, tint: mockBook.detail.tint }),
    ),
    bookId: "willows",
    onOpen: fn(),
    onBook: fn(),
    onBack: fn(),
  },
} satisfies Meta<typeof BookPage>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Cover beside the title in the tinted header; Read / Listen with the position in words. */
export const WithCover: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText(/^I\. The River Bank · .* left in the chapter$/),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText("Synced through chapter 2 of 3"),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Listen" }));
    await expect(args.onOpen).toHaveBeenCalledWith("listen");
    await expect(
      canvas.queryByRole("region", { name: "Needs review" }),
    ).toBeNull();
  },
};

export const WithCoverDark: Story = { globals: { theme: "dark" } };

/** No cover in the files: the generated one, on a neutral header. */
export const WithoutCover: Story = {
  args: {
    client: mockClient(
      undefined,
      as({ title: "Frankenstein", author: "Mary Shelley" }, false),
    ),
  },
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByText("Not started"),
    ).toBeInTheDocument();
  },
};

export const WithoutCoverDark: Story = {
  ...WithoutCover,
  globals: { theme: "dark" },
};

const dracula = mockBooks.find((b) => b.id === "dracula") as LibraryBook;

/** An unsure pairing: confirm it, or split a copy off. */
export const NeedsReviewPairing: Story = {
  args: {
    client: {
      ...mockClient(undefined, as(dracula, false)),
      review: fn(async (id: string) => id),
    },
    bookId: "dracula",
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const panel = within(
      await canvas.findByRole("region", { name: "Needs review" }),
    );
    await expect(
      panel.getByText("titles differ: “Dracula” and “Dracula's Guest”"),
    ).toBeInTheDocument();
    const seen = dracula.match.sources.map((s) => s.key);
    await userEvent.click(
      panel.getAllByRole("button", { name: "Not this book" })[1] as HTMLElement,
    );
    await expect(args.client.review).toHaveBeenCalledWith("dracula", "split", {
      seen,
      key: seen[1],
    });
    await userEvent.click(panel.getByRole("button", { name: "Looks right" }));
    await expect(args.client.review).toHaveBeenCalledWith(
      "dracula",
      "confirm",
      { seen },
    );
  },
};

/** Two copies of the ebook: choose one, or pair it with an audiobook. */
export const NeedsReviewDuplicates: Story = {
  args: {
    client: {
      ...mockClient(undefined, as({ ...mockDuplicates, audioMs: [] }, false)),
      review: fn(async (id: string) => id),
    },
    bookId: "emma",
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const panel = within(
      await canvas.findByRole("region", { name: "Needs review" }),
    );
    const seen = mockDuplicates.match.sources.map((s) => s.key);
    await userEvent.click(panel.getByRole("button", { name: "Use this copy" }));
    await expect(args.client.review).toHaveBeenCalledWith("emma", "choose", {
      seen,
      key: seen[1],
    });
    await userEvent.selectOptions(
      await panel.findByRole("combobox", { name: "Pair with" }),
      "Persuasion · Jane Austen",
    );
    await userEvent.click(panel.getByRole("button", { name: "Pair" }));
    await expect(args.client.review).toHaveBeenCalledWith("emma", "pair", {
      seen,
      with: "persuasion",
    });
  },
};

/**
 * The server refused: another device confirmed it meanwhile. The page shows the book as it
 * is now (no longer needing review) and still says why the tap did nothing.
 */
export const NeedsReviewConflict: Story = {
  args: (() => {
    const base = mockClient(undefined, as(dracula, false));
    let refused = false;
    return {
      client: {
        ...base,
        getBook: async (id: string) => {
          const b = await base.getBook(id);
          return refused
            ? { ...b, match: { ...b.match, state: "confident" as const } }
            : b;
        },
        review: async () => {
          refused = true;
          throw new Error("the server answered 409");
        },
      },
      bookId: "dracula",
    };
  })(),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Looks right" }),
    );
    await expect(await canvas.findByRole("alert")).toHaveTextContent("409");
    await expect(
      canvas.queryByRole("region", { name: "Needs review" }),
    ).toBeNull();
  },
};

/** Paired from the newer book: the pair keeps the other's id, so the page moves there. */
export const PairedIntoAnotherBook: Story = {
  args: {
    client: {
      ...mockClient(undefined, as({ ...mockDuplicates, audioMs: [] }, false)),
      review: fn(async () => "persuasion"),
    },
    bookId: "emma",
  },
  play: async ({ args, canvasElement }) => {
    const panel = within(
      await within(canvasElement).findByRole("region", {
        name: "Needs review",
      }),
    );
    await userEvent.selectOptions(
      await panel.findByRole("combobox", { name: "Pair with" }),
      "Persuasion · Jane Austen",
    );
    await userEvent.click(panel.getByRole("button", { name: "Pair" }));
    await expect(args.onBook).toHaveBeenCalledWith("persuasion");
  },
};

/** An EPUB the server can't read (DRM, damaged): the rest of the page still works. */
export const UnreadableEbook: Story = {
  args: {
    client: {
      ...mockClient(undefined, as({})),
      getContent: () => Promise.reject(new Error("the server answered 500")),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("button", { name: "Listen" }),
    ).toBeEnabled();
    await expect(canvas.queryByRole("alert")).toBeNull();
  },
};
