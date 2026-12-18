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
import { useState } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { failsOnce, unreachable } from "./failing";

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
      canvas.getByText("About 74% synced (6 min of 8 min)"),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText("Paired by title and author"),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText("Narrated by Mark F. Smith"),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Listen" }));
    await expect(args.onOpen).toHaveBeenCalledWith("listen");
    // The synopsis, a few lines of it until More.
    const about = canvas.getByRole("region", { name: "About this book" });
    await expect(about).toHaveTextContent(/^Meet little Mole/);
    const more = within(about).getByRole("button", { name: "More" });
    await userEvent.click(more);
    await expect(more).toHaveTextContent("Less");
    await expect(
      canvas.queryByRole("region", { name: "Needs review" }),
    ).toBeNull();
    await expect(canvas.queryByText(/abridged/)).toBeNull();
  },
};

/**
 * The marks, quiet at the end of the place line: finished, the line says so, and "Mark as
 * not finished" brings the place back; "Mark as not started" asks first, then forgets it.
 */
export const MarkFinished: Story = {
  args: { client: mockClient(undefined, as({})) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const place = /^I\. The River Bank · /;
    await userEvent.click(
      await canvas.findByRole("button", { name: "Mark as finished" }),
    );
    await expect(await canvas.findByText("Finished")).toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Mark as not finished" }),
    );
    await expect(await canvas.findByText(place)).toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Mark as not started" }),
    );
    const ask = within(await within(document.body).findByRole("dialog"));
    await userEvent.click(ask.getByRole("button", { name: "Cancel" }));
    await expect(canvas.getByText(place)).toBeInTheDocument();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Mark as not started" }),
    );
    await userEvent.click(
      within(await within(document.body).findByRole("dialog")).getByRole(
        "button",
        { name: "Mark as not started" },
      ),
    );
    await expect(await canvas.findByText("Not started")).toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Mark as not started" }),
    ).toBeNull();
  },
};

/** Tapping a chapter opens the reader at its start. */
export const ChapterTap: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const here = await canvas.findByRole("button", {
      name: /I\. The River Bank/,
    });
    await expect(here).toHaveAttribute("aria-current", "true");
    await userEvent.click(
      canvas.getByRole("button", { name: /II\. The Open Road/ }),
    );
    const start = mockBook.content.find((b) => b.text === "II. The Open Road");
    await expect(args.onOpen).toHaveBeenCalledWith("read", {
      block: start?.id,
    });
  },
};

/**
 * A short synopsis fits its four lines, so no More; narrowed (a phone turned), it runs over
 * them and More comes.
 */
export const SynopsisReflows: Story = {
  args: {
    client: mockClient(
      undefined,
      as({
        description:
          "Mole leaves his spring-cleaning for the river bank, and finds a friend in Ratty, and a world of boating and picnics beyond the Wild Wood.",
      }),
    ),
  },
  render: function Render(args) {
    const [width, setWidth] = useState(768);
    return (
      <div style={{ width }}>
        <button type="button" onClick={() => setWidth(200)}>
          Narrow
        </button>
        <BookPage {...args} />
      </div>
    );
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const about = await canvas.findByRole("region", {
      name: "About this book",
    });
    await expect(
      within(about).queryByRole("button", { name: "More" }),
    ).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: "Narrow" }));
    await expect(
      await within(about).findByRole("button", { name: "More" }),
    ).toBeInTheDocument();
  },
};

/** The fixture book with endnotes after it: Notes and two sections, none narrated. */
const withNotes = (): MockBook => {
  const b = as({});
  const spine = (b.content.at(-1)?.spine ?? 0) + 1;
  const notes = ["Notes", "Chapter 1", "Chapter 2"].flatMap((title, k) => [
    {
      id: `${spine + k}:h`,
      spine: spine + k,
      kind: "heading" as const,
      text: title,
    },
    {
      id: `${spine + k}:p`,
      spine: spine + k,
      kind: "paragraph" as const,
      text: "A source.",
    },
  ]);
  return {
    ...b,
    content: [...b.content, ...notes],
    map: b.map && {
      ...b.map,
      blocks: [
        ...b.map.blocks,
        ...notes.map((n) => ({ id: n.id, state: "unresolved" as const })),
      ],
    },
  };
};

/**
 * Endnotes: their sections sit inside Notes, not among the chapters, and the synced share
 * and the bar leave them out, saying so.
 */
export const WithNotes: Story = {
  args: { client: mockClient(undefined, withNotes()) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("About 74% synced (6 min of 8 min)"),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText(
        "Notes and sources aren't narrated, so they aren't counted.",
      ),
    ).toBeInTheDocument();
    const section = canvas.getByRole("button", { name: "Chapter 1" });
    const notes = canvas.getByRole("button", { name: "Notes" });
    await expect(section.getBoundingClientRect().left).toBeGreaterThan(
      notes.getBoundingClientRect().left,
    );
  },
};

/** An abridged audiobook: the map has the narrator skip much of the text, and the page says so. */
export const Abridged: Story = {
  args: {
    client: mockClient(undefined, {
      ...as({}),
      map: mockBook.map && {
        ...mockBook.map,
        blocks: mockBook.map.blocks.map((b) => ({
          ...b,
          skipped: b.state === "guessed",
        })),
      },
    }),
  },
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByText(
        "This audiobook is abridged, so the sync follows it loosely.",
      ),
    ).toBeInTheDocument();
  },
};

/** An ebook alone whose EPUB names a narrator: no "Narrated by" without audio. */
export const EbookOnlyWithNarrator: Story = {
  args: {
    client: mockClient(undefined, as({ status: "ebookOnly" })),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText("No audiobook")).toBeInTheDocument();
    await expect(canvas.queryByText(/^Narrated by/)).toBeNull();
  },
};

const persuasion = mockBooks.find((b) => b.id === "persuasion") as LibraryBook;

/**
 * An audiobook alone: its own chapters and the place in them, Listen, and a quiet "No
 * ebook". A chapter opens the player at its start.
 */
export const AudiobookOnly: Story = {
  args: {
    client: mockClient(undefined, {
      detail: {
        ...mockBook.detail,
        ...persuasion,
        audioMs: [3_600_000],
        audioChapters: [
          { title: "Chapter 1", startMs: 0 },
          { title: "Chapter 2", startMs: 1_200_000 },
          { title: "Chapter 3", startMs: 2_400_000 },
        ],
      },
      content: [],
      map: null,
      position: { blockId: "", ms: 1_500_000, mode: "listen", updatedAt: 1 },
    }),
    bookId: "persuasion",
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Chapter 2 · about 15 min left in the chapter"),
    ).toBeInTheDocument();
    await expect(canvas.getByText("No ebook")).toBeInTheDocument();
    await expect(canvas.queryByRole("button", { name: "Read" })).toBeNull();
    await expect(
      canvas.getByRole("button", { name: "Chapter 2" }),
    ).toHaveAttribute("aria-current", "true");
    await userEvent.click(canvas.getByRole("button", { name: "Chapter 3" }));
    await expect(args.onOpen).toHaveBeenCalledWith("listen", {
      ms: 2_400_000,
    });
  },
};

const at = (i: number) => mockBook.content[i]?.id ?? "";
const start = (i: number) => mockBook.map?.blocks[i]?.startMs ?? 0;
const withBookmarks = (b: MockBook): MockBook => ({
  ...b,
  bookmarks: [
    { id: "1", blockId: at(12), ms: null, note: "Toad's car", createdAt: 2 },
    { id: "2", blockId: at(3), ms: start(3) + 900, note: null, createdAt: 1 },
  ],
});

/**
 * Bookmarks in book order, each with its chapter, paragraph and note; a tap opens the book
 * there in the mode it was last in (Read here), and a note can be added from the list.
 */
export const Bookmarks: Story = {
  args: { client: mockClient(undefined, withBookmarks(as({}))) },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const list = await canvas.findByRole("region", { name: /Bookmarks/ });
    const rows = within(list).getAllByRole("listitem");
    await expect(rows[0]).toHaveTextContent(/^I\. The River Bank/);
    await expect(rows[1]).toHaveTextContent(/^II\. The Open Road.*Toad's car/);
    await userEvent.click(
      within(rows[0] as HTMLElement).getAllByRole("button")[0] as HTMLElement,
    );
    await expect(args.onOpen).toHaveBeenCalledWith("read", { block: at(3) });
    await userEvent.click(
      within(rows[0] as HTMLElement).getByRole("button", {
        name: "Add a note",
      }),
    );
    await userEvent.type(
      canvas.getByRole("textbox", { name: "Note" }),
      "Mole's boat{Enter}",
    );
    await expect(await within(list).findByText("Mole's boat")).toBeVisible();
    await userEvent.click(
      within(rows[1] as HTMLElement).getByRole("button", {
        name: "Remove the bookmark",
      }),
    );
    await expect(await within(list).findAllByRole("listitem")).toHaveLength(1);
  },
};

/**
 * Removing while a note is open saves the note, then removes, quick taps each count; with the
 * last one gone, so is the section. A note the server refuses stays open, as typed.
 */
export const BookmarksRemoveAll: Story = {
  args: { client: mockClient(undefined, withBookmarks(as({}))) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const list = await canvas.findByRole("region", { name: /Bookmarks/ });
    const rows = within(list).getAllByRole("listitem") as HTMLElement[];
    const [first, second] = rows as [HTMLElement, HTMLElement];
    await userEvent.click(
      within(first).getByRole("button", { name: "Add a note" }),
    );
    const long = "x".repeat(501);
    const note = canvas.getByRole("textbox", { name: "Note" });
    await userEvent.click(note);
    await userEvent.paste(long);
    await userEvent.keyboard("{Enter}");
    await expect(await within(list).findByRole("alert")).toHaveTextContent(
      "Keep the note under 500 characters.",
    );
    await expect(canvas.getByRole("textbox", { name: "Note" })).toHaveValue(
      long,
    );
    // The blur saves (and is refused again), then both removes run.
    await userEvent.click(
      within(first).getByRole("button", { name: "Remove the bookmark" }),
    );
    await userEvent.click(
      within(second).getByRole("button", { name: "Remove the bookmark" }),
    );
    await waitFor(() =>
      expect(canvas.queryByRole("region", { name: /Bookmarks/ })).toBeNull(),
    );
  },
};

/** Last listened: a bookmark opens the player at the time it was set. */
export const BookmarksListen: Story = {
  args: {
    client: mockClient(undefined, {
      ...withBookmarks(as({})),
      position: { blockId: at(2), ms: start(2), mode: "listen", updatedAt: 1 },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const list = await canvas.findByRole("region", { name: /Bookmarks/ });
    const first = within(list).getAllByRole("listitem")[0] as HTMLElement;
    await userEvent.click(
      within(first).getAllByRole("button")[0] as HTMLElement,
    );
    await expect(args.onOpen).toHaveBeenCalledWith("listen", {
      block: at(3),
      ms: start(3) + 900,
    });
  },
};

export const AudiobookOnlyDark: Story = {
  ...AudiobookOnly,
  globals: { theme: "dark" },
};

export const WithCoverDark: Story = { globals: { theme: "dark" } };

/**
 * No cover and no synopsis in the files: the generated cover, on a neutral header. Not
 * started, so the chapters are folded away, with their count.
 */
export const WithoutCover: Story = {
  args: {
    client: mockClient(
      undefined,
      as(
        { title: "Frankenstein", author: "Mary Shelley", description: null },
        false,
      ),
    ),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText("Not started")).toBeInTheDocument();
    await expect(
      canvas.queryByRole("region", { name: "About this book" }),
    ).toBeNull();
    const chapters = canvas.getByRole("group");
    await expect(chapters).not.toHaveAttribute("open");
    await expect(
      canvas.getByRole("heading", { name: "Chapters" }),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByText("Chapters", { selector: "span" }));
    await userEvent.click(
      canvas.getByRole("button", { name: /II\. The Open Road/ }),
    );
    await expect(args.onOpen).toHaveBeenCalledWith("read", {
      block: mockBook.content.find((b) => b.text === "II. The Open Road")?.id,
    });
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
    // Paths from the library folder, not the server's whole path.
    await expect(
      panel.getByText("ebooks/Bram Stoker/Dracula.epub"),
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

/** A reader, not an admin: the book is in review, but settling it isn't theirs to do. */
export const NeedsReviewAsReader: Story = {
  args: {
    client: (() => {
      const base = mockClient(undefined, as(dracula, false));
      return {
        ...base,
        auth: async () => {
          const { user, ...rest } = await base.auth();
          return { ...rest, user: user && { ...user, role: "user" as const } };
        },
      };
    })(),
    bookId: "dracula",
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "Dracula" });
    await expect(
      canvas.queryByRole("region", { name: "Needs review" }),
    ).toBeNull();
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
      withSeen: persuasion.match.sources.map((s) => s.key),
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

/**
 * Processing stopped: the page says why, and "Sync again" queues the book. Once queued, the
 * reason and the action go.
 */
export const NeedsAttention: Story = {
  args: (() => {
    let queued = false;
    const base = mockClient(
      undefined,
      as({
        status: "needsAttention",
        error:
          "downloading ggerganov/whisper.cpp/ggml-base.en.bin into /data/hf/hub: Permission denied (os error 13)",
      }),
    );
    return {
      client: {
        ...base,
        getBook: async (id: string) => {
          const b = await base.getBook(id);
          return queued ? { ...b, status: "queued" as const, error: null } : b;
        },
        process: fn(async () => {
          queued = true;
        }),
      },
    };
  })(),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText(/Permission denied/),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Sync again" }));
    await expect(args.client.process).toHaveBeenCalledWith("willows");
    await expect(
      await canvas.findByText(/queued for sync/),
    ).toBeInTheDocument();
    await expect(canvas.queryByText(/Permission denied/)).toBeNull();
    await expect(
      canvas.queryByRole("button", { name: "Sync again" }),
    ).toBeNull();
  },
};

/**
 * Ready, short of 100% only because some text isn't narrated, and nothing failed: no Sync
 * again, which would drop a working sync to come out the same. A failed chunk offers it.
 */
export const ReadyPartly: Story = {
  args: {
    client: mockClient(undefined, as({ status: "ready", sync: 54 })),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "Sync" });
    await expect(
      canvas.queryByRole("button", { name: "Sync again" }),
    ).toBeNull();
  },
};

export const ReadyWithAFailedChunk: Story = {
  args: {
    client: mockClient(
      undefined,
      as({
        status: "ready",
        sync: 54,
        error: "decoding /books/a.mp3: ffmpeg failed",
        jobs: { queued: 0, leased: 0, done: 39, failed: 1 },
      }),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("button", { name: "Sync again" }),
    ).toBeInTheDocument();
    await expect(canvas.getByText(/ffmpeg failed/)).toBeInTheDocument();
  },
};

/** Ready while processing improves the sync in the background (`DENSE_PASS`). */
export const ImprovingSync: Story = {
  args: {
    client: mockClient(
      undefined,
      as({
        status: "ready",
        improving: 40,
        jobs: { queued: 30, leased: 1, done: 140, failed: 0 },
      }),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText(/improving sync, 40% of the audio checked/),
    ).toBeInTheDocument();
  },
};

/** An EPUB the server can't read (DRM, damaged): the rest of the page still works. */
export const UnreadableEbook: Story = {
  args: {
    client: {
      ...mockClient(undefined, as({})),
      getContent: () => Promise.reject(new Error("the server answered 500")),
      getMap: () => Promise.reject(new Error("the server answered 500")),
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

/** A reload that fails once the book is shown keeps the page, and says so in it. */
export const ReloadFails: Story = {
  args: (() => {
    const base = mockClient(undefined, as(dracula, false));
    let loads = 0;
    return {
      client: {
        ...base,
        getBook: (id: string) =>
          loads++ === 0
            ? base.getBook(id)
            : Promise.reject(new Error("the server answered 503")),
      },
      bookId: "dracula",
    };
  })(),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Looks right" }),
    );
    await expect(await canvas.findByRole("alert")).toHaveTextContent("503");
    await expect(
      canvas.getByRole("heading", { name: "Dracula" }),
    ).toBeInTheDocument();
  },
};

/** Moving on while a slow book loads: its answer, when it comes, doesn't land on the next. */
export const SwitchingBooks: Story = {
  args: (() => {
    const base = mockClient(undefined, as({}));
    return {
      client: {
        ...base,
        getBook: async (id: string) => {
          const b = await base.getBook(id);
          if (id !== "slow") return b;
          await new Promise((r) => setTimeout(r, 300));
          return { ...b, title: "The Slow Book" };
        },
      },
      bookId: "slow",
    };
  })(),
  render: function Render(args) {
    const [id, setId] = useState(args.bookId);
    return (
      <>
        <button type="button" onClick={() => setId("willows")}>
          Next book
        </button>
        <BookPage {...args} bookId={id} />
      </>
    );
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Next book" }));
    await canvas.findByRole("heading", { name: "The Wind in the Willows" });
    await new Promise((r) => setTimeout(r, 500));
    await expect(canvas.queryByText("The Slow Book")).toBeNull();
  },
};

/**
 * A book in a series: the library's books of it in order, and the number it lacks as a
 * quiet line. A book in it opens its page.
 */
export const InThisSeries: Story = {
  args: {
    client: mockClient(
      undefined,
      as(mockBooks.find((b) => b.id === "anne-2") as LibraryBook, false),
    ),
    bookId: "anne-2",
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Anne of Green Gables #2"),
    ).toBeInTheDocument();
    const row = within(
      await canvas.findByRole("region", { name: "In this series" }),
    );
    const items = row.getAllByRole("listitem").map((li) => li.textContent);
    await expect(items).toEqual([
      expect.stringMatching(/#1Anne of Green Gables$/),
      expect.stringMatching(/#2Anne of Avonlea$/),
      "#3 not in library",
      expect.stringMatching(/#4Anne of Windy Poplars$/),
    ]);
    await expect(
      row.getByRole("button", { name: /Anne of Avonlea/ }),
    ).toHaveAttribute("aria-current", "true");
    await userEvent.click(row.getByRole("button", { name: /Green Gables/ }));
    await expect(args.onBook).toHaveBeenCalledWith("anne-1");
  },
};

/** The server doesn't answer (a link that opens the book on first launch, #135): the
 * library's plain words, and Try again opens the book. */
export const Unreachable: Story = {
  args: {
    server: "earmark.example.com",
    client: failsOnce(unreachable, "getBook", meta.args.client),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const alert = await canvas.findByRole("alert");
    await expect(alert).toHaveTextContent("Can't reach earmark.example.com");
    await expect(canvas.getByText(/No route to host/)).not.toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(
      await canvas.findByRole("heading", { name: "The Wind in the Willows" }),
    ).toBeInTheDocument();
  },
};
