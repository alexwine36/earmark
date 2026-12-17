import { APPEARANCE_KEY, type Appearance } from "@repo/screens/appearance";
import { LibraryScreen } from "@repo/screens/library";
import { mockBooks, mockClient } from "@repo/screens/mock-client";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, userEvent, within } from "storybook/test";
import { wide } from "./wide";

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
    onReview: fn(),
    filter: "",
    onFilter: fn(),
  },
  // The chip that's on, kept as the app keeps it.
  render: function Library(args) {
    const [filter, setFilter] = useState(args.filter);
    return (
      <LibraryScreen
        {...args}
        filter={filter}
        onFilter={(f) => {
          setFilter(f);
          args.onFilter(f);
        }}
      />
    );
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
    // The book opened last, not the first in the list, and where it is in words.
    await expect(cont.getByText("The Wind in the Willows")).toBeInTheDocument();
    await expect(
      cont.getByText("I. The River Bank · about 12 min left in the chapter"),
    ).toBeInTheDocument();
    await userEvent.click(cont.getByRole("button", { name: "Listen" }));
    await expect(args.onOpen).toHaveBeenCalledWith("willows", "listen");
    await userEvent.click(canvas.getByRole("button", { name: /^Middlemarch/ }));
    await expect(args.onBook).toHaveBeenCalledWith("middlemarch");
    await expect(canvas.getByText("8 books")).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("radio", { name: "Needs review" }));
    await expect(canvas.getByText("1 book")).toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: /Dracula.*Needs review/ }),
    ).toBeInTheDocument();
    // An admin can fix matches from here.
    await userEvent.click(canvas.getByRole("button", { name: /^Fix matches/ }));
    await expect(args.onReview).toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("radio", { name: "Audiobook" }));
    await expect(canvas.getByText("4 books")).toBeInTheDocument();
  },
};

/** With nothing to review, the Needs review chip offers no Fix matches link. */
export const NothingToReview: Story = {
  args: {
    client: mockClient(
      mockBooks.filter((b) => b.match.state !== "needsReview"),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("radio", { name: "Needs review" }),
    );
    await expect(canvas.getByText("No books need review.")).toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: /^Fix matches/ }),
    ).toBeNull();
  },
};

/**
 * Wide: beside the sidebar, which holds the filters (Reading is on) and Settings, so the
 * chips and the Settings button aren't there twice.
 */
export const Wide: Story = {
  args: { filter: "reading" },
  decorators: [wide("/?filter=reading")],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const sidebar = within(
      await canvas.findByRole("navigation", { name: "Sidebar" }),
    );
    const reading = sidebar.getByRole("link", { name: "Reading" });
    await expect(reading).toHaveAttribute("aria-current", "page");
    await expect(reading).toHaveAttribute("href", "/?filter=reading");
    await expect(
      sidebar.getByRole("link", { name: "Appearance" }),
    ).toBeVisible();
    await expect(await canvas.findByText(/^\d+ books?$/)).toBeInTheDocument();
    await expect(
      canvas.queryByRole("radiogroup", { name: "Filter" }),
    ).toBeNull();
    await expect(canvas.queryByRole("button", { name: "Settings" })).toBeNull();
  },
};

/** Narrow: no sidebar, and the chips and Settings button as ever. */
export const Narrow: Story = {
  decorators: [wide("/", "390px")],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("radiogroup", { name: "Filter" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Settings" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("navigation", { name: "Sidebar" }),
    ).toBeNull();
  },
};

/** Two per row, with the 5 px progress bar. */
export const Large: Story = { beforeEach: sized("large") };

/** Rows with a status line, and the progress bar on an opened book's cover. */
export const List: Story = {
  beforeEach: sized("list"),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Readable · sync 41%"),
    ).toBeInTheDocument();
    const library = canvas.getByRole("list", { name: "Library" });
    // The reader's word for an unsure match, not the server's "Imported".
    await expect(within(library).getByText("Needs review")).toBeInTheDocument();
    await expect(canvas.queryByText(/Imported/)).toBeNull();
    // The Wind in the Willows, 6% in.
    await expect(
      library.querySelector('[style*="width: 6%"]'),
    ).toBeInTheDocument();
  },
};

/**
 * Continue on an audiobook: Listen, and a quiet "No ebook" where Read would be. A position
 * saved before places were says the author and the percentage instead.
 */
export const ContinueOneFormat: Story = {
  args: {
    client: mockClient(
      mockBooks.map((b) =>
        b.id === "persuasion" ? { ...b, openedAt: 9, place: null } : b,
      ),
    ),
  },
  play: async ({ canvasElement }) => {
    const cont = within(
      await within(canvasElement).findByRole("region", { name: "Continue" }),
    );
    await expect(cont.getByText("Jane Austen · 100%")).toBeInTheDocument();
    await expect(cont.getByText("No ebook")).toBeInTheDocument();
    await expect(cont.queryByRole("button", { name: "Read" })).toBeNull();
    await expect(cont.getByRole("button", { name: "Listen" })).toBeEnabled();
  },
};

/**
 * The Wind in the Willows finished: it leaves Continue and Reading, and the Finished chip
 * holds it. Continue moves on to the book opened before it.
 */
export const Finished: Story = {
  args: {
    client: mockClient(
      mockBooks.map((b) => (b.id === "willows" ? { ...b, finishedAt: 3 } : b)),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const cont = await canvas.findByRole("region", { name: "Continue" });
    await expect(cont).not.toHaveTextContent("The Wind in the Willows");
    await userEvent.click(canvas.getByRole("radio", { name: "Reading" }));
    await expect(
      canvas.queryByRole("button", { name: /^The Wind in the Willows/ }),
    ).toBeNull();
    await userEvent.click(canvas.getByRole("radio", { name: "Finished" }));
    await expect(canvas.getByText("1 book")).toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: /^The Wind in the Willows/ }),
    ).toBeInTheDocument();
  },
};

/** Search narrows the list, with the chip and the sort; Continue stays as it is. */
export const Search: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const search = await canvas.findByRole("searchbox", {
      name: "Search the library",
    });
    await userEvent.type(search, "austen");
    await expect(canvas.getByText("1 book")).toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: /^Persuasion/ }),
    ).toBeInTheDocument();
    await expect(
      canvas.getByRole("region", { name: "Continue" }),
    ).toHaveTextContent("The Wind in the Willows");
    // Persuasion is an audiobook: the chip hides it, and the message says so.
    await userEvent.click(canvas.getByRole("radio", { name: "Ebook" }));
    await expect(
      canvas.getByText("Nothing in Ebook matches “austen”."),
    ).toBeInTheDocument();
  },
};

/** A search that finds nothing says so. */
export const SearchNoMatch: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.type(
      await canvas.findByRole("searchbox", { name: "Search the library" }),
      "tolstoy",
    );
    await expect(canvas.getByText("0 books")).toBeInTheDocument();
    await expect(
      canvas.getByText("No books match “tolstoy”."),
    ).toBeInTheDocument();
  },
};

/** Added: the books the scan found last come first. */
export const AddedSort: Story = {
  beforeEach: sized("list"),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.selectOptions(
      await canvas.findByRole("combobox", { name: "Sort" }),
      "added",
    );
    const titles = within(canvas.getByRole("list", { name: "Library" }))
      .getAllByRole("listitem")
      .map((li) => li.textContent);
    await expect(titles[0]).toMatch(/^Persuasion/);
    await expect(titles[1]).toMatch(/^Frankenstein/);
  },
};

/** Series: each series in order of its numbers, then the books in none; the number under the title. */
export const SeriesSort: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.selectOptions(
      await canvas.findByRole("combobox", { name: "Sort" }),
      "series",
    );
    const titles = within(canvas.getByRole("list", { name: "Library" }))
      .getAllByRole("listitem")
      .map((li) => li.textContent);
    await expect(titles.slice(0, 3)).toEqual([
      expect.stringContaining("Anne of Green Gables #1"),
      expect.stringContaining("Anne of Green Gables #2"),
      expect.stringContaining("Anne of Green Gables #4"),
    ]);
  },
};

/**
 * Anne of Green Gables finished, read last as an ebook: Continue offers #2, with Read in the
 * cover's hue. #4 doesn't follow #2 (the library has no #3).
 */
export const UpNext: Story = {
  args: {
    client: mockClient(
      mockBooks.map((b) =>
        b.id === "anne-1"
          ? { ...b, openedAt: 9, finishedAt: 9, mode: "read" as const }
          : b,
      ),
    ),
  },
  play: async ({ args, canvasElement }) => {
    const cont = within(
      await within(canvasElement).findByRole("region", { name: "Continue" }),
    );
    await expect(cont.getByText("Up next")).toBeInTheDocument();
    await expect(
      cont.getByRole("heading", { name: "Anne of Avonlea" }),
    ).toBeInTheDocument();
    await expect(cont.getByText("Anne of Green Gables #2")).toBeInTheDocument();
    await expect(cont.getByRole("button", { name: "Read" })).toHaveClass(
      "bg-tint-button",
    );
    await userEvent.click(cont.getByRole("button", { name: "Read" }));
    await expect(args.onOpen).toHaveBeenCalledWith("anne-2", "read");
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
    await canvas.findByText("8 books");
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
      unreadable: [],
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
      unreadable: [],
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

/** Rejects as the HTTP client does when the server (or the app's proxy) answers `code`. */
const refused = (code: string, message: string, status: number) => () =>
  Promise.reject(Object.assign(new Error(message), { code, status }));

/** A client whose library fails with `fail` the first time, then loads. */
const failsOnce = (fail: () => Promise<never>) => {
  const client = mockClient();
  let tries = 0;
  return {
    ...client,
    listBooks: () => (tries++ ? client.listBooks() : fail()),
  };
};

/** The mobile app's answer when its token refresh gets no answer (#133). */
const unreachable = () =>
  failsOnce(
    refused(
      "unreachable",
      "The server can't be reached: error sending request for url (https://earmark.example.com/api/auth/mobile/token): client error (Connect): No route to host (os error 65)",
      502,
    ),
  );

/** No answer from the server (the iPhone's first launch, #133): the plain words, what to
 * check, the error behind Details, and Try again loads the library. */
export const Unreachable: Story = {
  args: {
    server: "earmark.example.com",
    client: unreachable(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const alert = await canvas.findByRole("alert");
    await expect(alert).toHaveTextContent("Can't reach earmark.example.com");
    await expect(alert).toHaveTextContent("same network or VPN");
    await expect(alert).not.toHaveTextContent("Local Network");
    await expect(canvas.getByText(/No route to host/)).not.toBeVisible();
    await userEvent.click(canvas.getByText("Details"));
    await expect(canvas.getByText(/No route to host/)).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(await canvas.findByText("8 books")).toBeInTheDocument();
  },
};

/** In the iPhone app, narrow: the Local Network step too, and the details wrap instead of
 * running off the screen. */
export const UnreachableNarrow: Story = {
  args: { server: "earmark.example.com", client: unreachable(), iPhone: true },
  decorators: [
    (Story) => (
      <div style={{ width: 320 }}>
        <Story />
      </div>
    ),
  ],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByText("Details"));
    const alert = canvas.getByRole("alert");
    await expect(alert).toHaveTextContent("Local Network");
    await expect(alert.scrollWidth).toBeLessThanOrEqual(alert.clientWidth);
  },
};

/** Signed out: sign in again, no Try again (it would only be refused again). */
export const SignedOut: Story = {
  args: {
    client: failsOnce(refused("signed_out", "Sign in again.", 401)),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "You're signed out",
    );
    await expect(
      canvas.queryByRole("button", { name: "Try again" }),
    ).toBeNull();
    await userEvent.click(
      canvas.getByRole("button", { name: "Open Settings" }),
    );
    await expect(args.onSettings).toHaveBeenCalled();
  },
};

/** The server's own failure: it tries again by itself, and the library comes in. */
export const ServerError: Story = {
  args: {
    client: failsOnce(() => Promise.reject(new Error("database is locked"))),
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

/** The network comes back: it tries at once, not at the next step of the backoff. */
export const NetworkBack: Story = {
  args: {
    client: failsOnce(() => Promise.reject(new TypeError("Load failed"))),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("alert");
    window.dispatchEvent(new Event("online"));
    await expect(
      await canvas.findByText("8 books", {}, { timeout: 500 }),
    ).toBeInTheDocument();
  },
};
