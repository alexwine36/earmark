import {
  BookScreen,
  type CreatePlayer,
  DEFAULT_SETTINGS,
  SETTINGS_KEY,
} from "@repo/screens/book";
import type { ContentBlock, Position } from "@repo/screens/client";
import {
  type MockBook,
  mockAudio,
  mockBook,
  mockClient,
} from "@repo/screens/mock-client";
import { type WebPlayer, webPlayer } from "@repo/screens/web-player";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  expect,
  fireEvent,
  fn,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import { failsOnce } from "./failing";

// The fixture: chapter I is blocks 0–9 (5 is a close match), chapter II 10–16 (11–15 close
// matches between two anchors), chapter III 17–22 (20–22 not synced yet).
const blocks = mockBook.map?.blocks ?? [];
const start = (i: number) => blocks[i]?.startMs ?? 0;
/** Book block `i` on the page. */
const block = (root: HTMLElement, i: number) => {
  const b = root.querySelector<HTMLElement>(`[data-i="${i}"]`);
  if (!b) throw new Error(`block ${i} isn't on the page`);
  return b;
};

function book(position: Partial<Position> & { index: number }): MockBook {
  return {
    ...mockBook,
    position: {
      blockId: mockBook.content[position.index]?.id ?? "",
      ms: position.ms ?? start(position.index),
      mode: position.mode ?? "read",
      updatedAt: position.updatedAt ?? 0,
      rate: position.rate,
      pausedAt: position.pausedAt,
    },
  };
}

const client = (b: MockBook) => mockClient(undefined, b);

function settings(s: object) {
  return () => {
    localStorage.setItem(
      SETTINGS_KEY,
      JSON.stringify({ ...DEFAULT_SETTINGS, ...s }),
    );
    return () => localStorage.removeItem(SETTINGS_KEY);
  };
}

// The story's player, to check the real <audio> element against the map.
let current: { player: WebPlayer; audioMs: number[] } | undefined;
const createPlayer: CreatePlayer = (_, audioMs) => {
  const player = webPlayer(audioMs, mockAudio(audioMs));
  current = { player, audioMs };
  return player;
};
const audio = () => {
  if (!current) throw new Error("no player yet");
  return current.player.audio;
};

/** The playhead in ms across all files: the file playing, then the element's time. */
function playhead() {
  if (!current) return 0;
  const { player, audioMs } = current;
  const before = audioMs.slice(0, player.file).reduce((a, b) => a + b, 0);
  return before + player.audio.currentTime * 1000;
}

async function expectPlayhead(ms: number) {
  await waitFor(() => expect(Math.abs(playhead() - ms)).toBeLessThan(800), {
    timeout: 4000,
  });
}

const noCover = (b: MockBook): MockBook => ({
  ...b,
  detail: { ...b.detail, cover: null, tint: null },
});

const meta = {
  title: "Screens/Book",
  component: BookScreen,
  parameters: { layout: "fullscreen" },
  beforeEach: settings({}),
  args: {
    client: client(book({ index: 2 })),
    createPlayer,
    bookId: "willows",
    onBack: fn(),
  },
} satisfies Meta<typeof BookScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Text first (on Dusk, the page in a dark theme): the title, the page and its number; no controls until a tap. */
export const Read: Story = {
  globals: { theme: "dark" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("article", { name: "Book text" }),
    ).toBeInTheDocument();
    await expect(
      canvas.getByRole("heading", { name: "I. The River Bank", level: 2 }),
    ).toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Back to the book" }),
    ).toBeNull();
    await expect(
      canvas.queryByRole("button", { name: "Listen from here" }),
    ).toBeNull();
    await expect(
      canvas.getByRole("progressbar", { name: "Book progress" }),
    ).toBeVisible();
  },
};

export const ReadLight: Story = { beforeEach: settings({ page: "day" }) };

/** The background an element with these data attributes and class gets, from a probe. */
function probeBackground(
  root: HTMLElement,
  data: Record<string, string>,
  className = "",
) {
  const probe = document.createElement("div");
  Object.assign(probe.dataset, data);
  probe.className = className;
  root.append(probe);
  const colour = getComputedStyle(probe).backgroundColor;
  probe.remove();
  return colour;
}

const pageColour = (root: HTMLElement, page: string) =>
  probeBackground(root, { page }, "bg-page");

/** The reader's page, the element the book screen colours. */
const readerPage = async (root: HTMLElement) =>
  (
    await within(root).findByRole("article", { name: "Book text" })
  ).closest<HTMLElement>(".bg-page");

/**
 * No page picked in Aa (here a Dusk saved as the old default, with another setting): the
 * page follows the app theme, Day in light. A pick sticks, whatever the theme.
 */
export const PageFollowsTheme: Story = {
  beforeEach: () => {
    // As stored before `pagePicked` existed.
    localStorage.setItem(
      SETTINGS_KEY,
      JSON.stringify({ page: "dusk", fontSize: 23 }),
    );
    return () => localStorage.removeItem(SETTINGS_KEY);
  },
  play: async ({ canvasElement }) => {
    const page = await readerPage(canvasElement);
    if (!page) throw new Error("no reader page");
    await expect(getComputedStyle(page).backgroundColor).toBe(
      pageColour(canvasElement, "day"),
    );
    document.documentElement.classList.add("dark");
    try {
      await expect(getComputedStyle(page).backgroundColor).toBe(
        pageColour(canvasElement, "dusk"),
      );
    } finally {
      document.documentElement.classList.remove("dark");
    }
    // Picking Dusk in Aa keeps it in the light theme.
    await userEvent.click(
      await showControls(canvasElement).then((c) =>
        c.getByRole("button", { name: "Reading settings" }),
      ),
    );
    const body = within(document.body);
    await userEvent.click(await body.findByRole("radio", { name: /Dusk/ }));
    await waitFor(() =>
      expect(getComputedStyle(page).backgroundColor).toBe(
        pageColour(canvasElement, "dusk"),
      ),
    );
  },
};

/**
 * Opened from a chapter on the book page: at its start, not at the saved position, with the
 * audio there too; then the link is spent, so a reload opens at the saved position.
 */
export const OpensAtChapter: Story = {
  args: { block: mockBook.content[17]?.id, onOpened: fn() },
  play: async ({ canvasElement, args }) => {
    await expect(
      await within(canvasElement).findByRole("heading", {
        name: "III. The Wild Wood",
        level: 2,
      }),
    ).toBeVisible();
    await expectPlayhead(start(17));
    await expect(args.onOpened).toHaveBeenCalledOnce();
  },
};

/** A link's audio time is for Listen: in Read it doesn't start playing. */
export const AudioTimeInRead: Story = {
  args: { ms: 20_000 },
  play: async ({ canvasElement }) => {
    await within(canvasElement).findByRole("article", { name: "Book text" });
    await expectPlayhead(start(2));
    await expect(audio().paused).toBe(true);
  },
};

const finish = fn(async () => {});
const keep = fn(async () => {});
/**
 * A book finished at its end opens at its start, not at the end, and nothing is
 * saved until the reader moves: it stays finished, and its place stays as it was.
 */
export const FinishedOpensAtStart: Story = {
  args: {
    client: {
      ...client({
        ...book({ index: 22 }),
        detail: { ...mockBook.detail, finishedAt: 1 },
      }),
      setFinished: finish,
      savePosition: keep,
    },
  },
  beforeEach: () => {
    finish.mockClear();
    keep.mockClear();
  },
  play: async ({ canvasElement }) => {
    const text = await within(canvasElement).findByRole("article", {
      name: "Book text",
    });
    await expect(block(text, 0)).toBeInTheDocument();
    await expect(text.querySelector('[data-i="22"]')).toBeNull();
    await expectPlayhead(start(0));
    // Past the saver's 2 s debounce.
    await new Promise((r) => setTimeout(r, 2500));
    await expect(finish).not.toHaveBeenCalled();
    await expect(keep).not.toHaveBeenCalled();
  },
};

/** The fixture with Notes after chapter III, as many books end. */
const withNotes = (index: number | string): MockBook => {
  const spine = Math.max(...mockBook.content.map((b) => b.spine)) + 1;
  const b = book({ index: typeof index === "number" ? index : 0 });
  return {
    ...b,
    content: [
      ...mockBook.content,
      { id: "n1", spine, kind: "heading", text: "Notes" },
      { id: "n2", spine, kind: "paragraph", text: "1. Where the river rises." },
    ],
    position:
      typeof index === "string" && b.position
        ? { ...b.position, blockId: index }
        : b.position,
  };
};

/** Opened at the last narrated block (the end of chapter III): the save there finishes it. */
export const ReachingTheEndFinishes: Story = {
  args: { client: { ...client(withNotes(22)), setFinished: finish } },
  beforeEach: () => finish.mockClear(),
  play: async ({ canvasElement }) => {
    await within(canvasElement).findByRole("article", { name: "Book text" });
    await waitFor(
      () => expect(finish).toHaveBeenCalledWith(expect.anything(), true, false),
      { timeout: 3000 },
    );
  },
};

/** In the Notes after it, the book isn't finished: they aren't narrated. */
export const NotesDontFinish: Story = {
  args: { client: { ...client(withNotes("n1")), setFinished: finish } },
  beforeEach: () => finish.mockClear(),
  play: async ({ canvasElement }) => {
    const text = await within(canvasElement).findByRole("article", {
      name: "Book text",
    });
    await expect(text).toHaveTextContent("Where the river rises.");
    // Past the saver's 2 s debounce.
    await new Promise((r) => setTimeout(r, 2500));
    await expect(finish).not.toHaveBeenCalled();
  },
};

const kept = fn(async (_id: string, _p: unknown) => {});
/**
 * Marked finished by mistake in chapter II: it opens there, not at its start, and turning
 * the page saves on from there and cancels the mark.
 */
export const MarkedFinishedMidBook: Story = {
  args: {
    client: {
      ...client({
        ...book({ index: 10 }),
        detail: { ...mockBook.detail, finishedAt: 1 },
      }),
      setFinished: finish,
      savePosition: kept,
    },
  },
  beforeEach: () => {
    finish.mockClear();
    kept.mockClear();
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const text = await canvas.findByRole("article", { name: "Book text" });
    await expect(block(text, 10)).toBeInTheDocument();
    await expect(text.querySelector('[data-i="0"]')).toBeNull();
    await laidOut(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    const at = (id: string) => mockBook.content.findIndex((b) => b.id === id);
    await waitFor(
      () => {
        const saved = kept.mock.lastCall?.[1] as
          | { blockId: string }
          | undefined;
        expect(at(saved?.blockId ?? "")).toBeGreaterThanOrEqual(10);
      },
      { timeout: 4000 },
    );
    await expect(finish).toHaveBeenCalledWith(expect.anything(), false, false);
  },
};

const saved = fn(async () => {});
/**
 * Both formats, but the text didn't load: the audio still plays, with a word on the ebook,
 * and no position is saved over the reading one.
 */
export const TextFailedToLoad: Story = {
  args: {
    client: {
      ...client(book({ index: 2 })),
      getContent: () => Promise.reject(new Error("the server answered 500")),
      savePosition: saved,
    },
  },
  beforeEach: () => saved.mockClear(),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("The ebook couldn't be opened."),
    ).toBeVisible();
    await expect(canvas.queryByRole("alert")).toBeNull();
    // Past the saver's 2 s debounce.
    await new Promise((r) => setTimeout(r, 2500));
    await expect(saved).not.toHaveBeenCalled();
  },
};

/**
 * An audiobook alone (the server has no text for it): the player, named by the audiobook's
 * own chapters, opened at the chapter tapped on the book page, and without Read.
 */
export const AudiobookOnly: Story = {
  args: {
    mode: "listen",
    ms: 20_000,
    client: {
      ...client({
        ...noCover(mockBook),
        detail: {
          ...noCover(mockBook).detail,
          status: "audiobookOnly",
          audioMs: [60_000],
          audioChapters: [
            { title: "Opening", startMs: 0 },
            { title: "The Meadow", startMs: 15_000 },
          ],
        },
      }),
      getContent: () => Promise.reject(new Error("the server answered 404")),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText("The Meadow")).toBeInTheDocument();
    await expect(canvas.queryByRole("alert")).toBeNull();
    // Nothing to read: no Read switch.
    await expect(canvas.queryByRole("button", { name: "Read" })).toBeNull();
    await expectPlayhead(20_000);
  },
};

const pageNumber = (root: HTMLElement) =>
  Number(root.querySelector("[data-page-number]")?.textContent);

/** Waits until the reader has laid out its pages (the number shows then); returns it. */
const laidOut = (root: HTMLElement) =>
  waitFor(() => {
    expect(pageNumber(root)).toBeGreaterThan(0);
    return pageNumber(root);
  });

/** Shows the controls the way a keyboard does; a tap in the middle does the same. */
async function showControls(root: HTMLElement) {
  const canvas = within(root);
  await laidOut(root);
  await userEvent.click(
    await canvas.findByRole("button", { name: "Show controls" }),
  );
  return canvas;
}

/** A tap in the middle (on Dusk): the top bar and the bottom panel over the dimmed page. */
export const Controls: Story = {
  globals: { theme: "dark" },
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    await expect(
      canvas.getByRole("button", { name: "Back to the book" }),
    ).toHaveFocus();
    await expect(
      canvas.getByRole("button", { name: "Contents" }),
    ).toBeVisible();
    await expect(canvas.getByRole("slider", { name: "Page" })).toBeVisible();
    await expect(
      canvas.getByText(/^p\. \d+ of \d+ · .* left in chapter$/),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Listen from here" }),
    ).toBeVisible();
    // The page behind is inert: arrow keys don't turn it, even with focus off the controls.
    const before = pageNumber(canvasElement);
    (document.activeElement as HTMLElement | null)?.blur();
    await userEvent.keyboard("{ArrowRight}");
    await expect(pageNumber(canvasElement)).toBe(before);
    // Escape closes them and hands focus back.
    canvas.getByRole("button", { name: "Back to the book" }).focus();
    await userEvent.keyboard("{Escape}");
    await expect(
      canvas.queryByRole("button", { name: "Back to the book" }),
    ).toBeNull();
    await expect(
      canvas.getByRole("button", { name: "Show controls" }),
    ).toHaveFocus();
  },
};

export const ControlsLight: Story = {
  beforeEach: settings({ page: "day" }),
  play: Controls.play,
};

/** Opens search from the controls and types `q`; gives the page and the search panel. */
async function searchFor(root: HTMLElement, q: string) {
  const canvas = await showControls(root);
  const body = within(root.ownerDocument.body);
  await userEvent.click(
    canvas.getByRole("button", { name: "Search the book" }),
  );
  await userEvent.type(
    await body.findByRole("searchbox", { name: "Search the book" }),
    q,
  );
  return {
    canvas,
    panel: within(body.getByRole("dialog", { name: "Search the book" })),
  };
}

/**
 * Search: each match with the words around it and its chapter. Escape closes it where you
 * were; picking one opens the reader there, its paragraph washed.
 */
export const Search: Story = {
  play: async ({ canvasElement }) => {
    const { canvas, panel } = await searchFor(canvasElement, "rabbit");
    await expect(await panel.findByText("2 matches")).toBeVisible();
    await expect(panel.getByText("III. The Wild Wood")).toBeVisible();
    const before = pageNumber(canvasElement);
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        within(canvasElement.ownerDocument.body).queryByRole("dialog", {
          name: "Search the book",
        }),
      ).toBeNull(),
    );
    await expect(pageNumber(canvasElement)).toBe(before);
    await userEvent.click(
      canvas.getByRole("button", { name: "Search the book" }),
    );
    // The panel keeps the last search.
    const results = within(
      await within(canvasElement.ownerDocument.body).findByRole("dialog", {
        name: "Search the book",
      }),
    );
    const second = (
      await results.findAllByRole("button", { name: /rabbit/ })
    )[1];
    if (!second) throw new Error("no second match");
    await userEvent.click(second);
    await expect(
      await canvas.findByRole("heading", { name: /^III\./, level: 2 }),
    ).toBeVisible();
    await waitFor(() =>
      expect(block(canvasElement, 19)).toHaveAttribute("data-land", "anchored"),
    );
  },
};

/** The same in the scrolling layout. */
export const SearchScrolling: Story = {
  beforeEach: settings({ layout: "scroll" }),
  play: Search.play,
};

/** A search that finds nothing says so. */
export const SearchNothingFound: Story = {
  play: async ({ canvasElement }) => {
    const { panel } = await searchFor(canvasElement, "motor-car");
    await expect(await panel.findByText("Nothing found")).toBeVisible();
  },
};

/** While the server searches (here, never done). */
export const SearchLoading: Story = {
  args: {
    client: {
      ...client(book({ index: 2 })),
      search: () => new Promise(() => {}),
    },
  },
  play: async ({ canvasElement }) => {
    const { panel } = await searchFor(canvasElement, "rabbit");
    await expect(await panel.findByText("Searching…")).toBeVisible();
  },
};

/** Contents goes to another chapter; closing it with Escape leaves the controls open. */
export const Contents: Story = {
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "Contents" }));
    await body.findByRole("dialog", { name: "Contents" });
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(body.queryByRole("dialog", { name: "Contents" })).toBeNull(),
    );
    await expect(
      canvas.getByRole("button", { name: "Back to the book" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Contents" }));
    await userEvent.click(await body.findByRole("button", { name: /^II\./ }));
    await expect(
      await canvas.findByRole("heading", { name: /^II\./, level: 2 }),
    ).toBeVisible();
  },
};

/**
 * The book's own table of contents starts a "Coda" partway through chapter III's file:
 * opened past it, the top bar and Contents name it, by the reading line.
 */
export const ChapterPartwayThroughAFile: Story = {
  args: {
    client: client({
      ...book({ index: 21 }),
      content: mockBook.content.map((b, i) =>
        i === 20 ? { ...b, nav: { title: "Coda", depth: 0 } } : b,
      ),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    await expect(
      canvas.getByRole("heading", { name: "Coda", level: 1 }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Contents" }));
    const body = within(canvasElement.ownerDocument.body);
    await expect(
      await body.findByRole("button", { name: "Coda" }),
    ).toHaveAttribute("aria-current", "true");
  },
};

/**
 * The fixture with the book's own contents page first: one link per entry, to a chapter's
 * start and to a paragraph inside chapter III (an `#id` link); `more` entries after them
 * make the contents run over several pages.
 */
function withContents(more = 0): MockBook {
  const c = mockBook.content;
  const entry = (text: string, to: number, n = 0): ContentBlock => ({
    id: `0:/toc[${to}/${n}]`,
    spine: 0,
    kind: "paragraph",
    text,
    link: c[to]?.id,
  });
  const contents: ContentBlock[] = [
    { id: "0:/toc", spine: 0, kind: "heading", text: "CONTENTS" },
    entry("II. The Open Road", 10),
    entry("Into the Wild Wood", 20),
    ...Array.from({ length: more }, (_, n) =>
      entry(
        `Part ${n + 1}: by the river, on the open road and into the Wild Wood`,
        10,
        n,
      ),
    ),
  ];
  return {
    ...mockBook,
    content: [...contents, ...c.map((b) => ({ ...b, spine: b.spine + 1 }))],
    map: mockBook.map && {
      ...mockBook.map,
      blocks: [
        ...contents.map((b) => ({
          id: b.id,
          state: "unresolved" as const,
          startMs: null,
        })),
        ...mockBook.map.blocks,
      ],
      anchors: mockBook.map.anchors.map(([t, i]) => [t, i + contents.length]),
    },
    position: null,
  };
}

/**
 * A tap on a contents entry opens its chapter, even at the entry's left end, inside the
 * previous-page zone: the link wins.
 */
export const ContentsPageLinks: Story = {
  args: { client: client(withContents()) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const entry = await canvas.findByRole("button", {
      name: "II. The Open Road",
    });
    await laidOut(canvasElement);
    const r = entry.getBoundingClientRect();
    const left = canvasElement.ownerDocument.elementFromPoint(
      r.left + 4,
      r.top + r.height / 2,
    );
    await expect(left).toBe(entry);
    await userEvent.pointer({
      keys: "[MouseLeft]",
      target: entry,
      coords: { clientX: r.left + 4, clientY: r.top + r.height / 2 },
    });
    await expect(
      await canvas.findByRole("heading", { name: /^II\./, level: 2 }),
    ).toBeVisible();
  },
};

/** An entry to a paragraph inside a chapter (an `#id` link) opens at that paragraph. */
export const ContentsLinkToParagraph: Story = {
  args: { client: client(withContents()) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const entry = await canvas.findByRole("button", {
      name: "Into the Wild Wood",
    });
    await laidOut(canvasElement);
    const page = entry.closest("article")?.parentElement as HTMLElement;
    await userEvent.click(entry);
    await waitFor(() => {
      const target = block(canvasElement, 23).getBoundingClientRect();
      const shown = page.getBoundingClientRect();
      expect(target.left).toBeGreaterThanOrEqual(shown.left);
      expect(target.right).toBeLessThanOrEqual(shown.right);
    });
  },
};

/** A long contents page, with nothing synced, so Listen says why in a pill. */
const longContents = (): MockBook => ({ ...withContents(80), map: null });

/** A pill floating over the contents takes its own taps: an entry under it doesn't. */
export const ContentsUnderAPill: Story = {
  args: { client: client(longContents()) },
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Listen from here · not synced" }),
    );
    await userEvent.keyboard("{Escape}");
    const pill = canvas.getByRole("status").getBoundingClientRect();
    const doc = canvasElement.ownerDocument;
    // A spot of the pill with an entry under it.
    const spots = Array.from({ length: 50 }, (_, k) => [
      pill.left + ((k % 10) + 0.5) * (pill.width / 10),
      pill.top + (Math.floor(k / 10) + 0.5) * (pill.height / 5),
    ]);
    const over = spots
      .map(([x = 0, y = 0]) => doc.elementsFromPoint(x, y))
      .find((at) => at.some((e) => e.hasAttribute("data-link")));
    if (!over) throw new Error("no entry under the pill");
    await expect(over[0]?.closest("[role=status]")).not.toBeNull();
  },
};

/** Tabbing to an entry on the next page turns to that whole page, not part-way to it. */
export const ContentsTabToNextPage: Story = {
  args: { client: client(longContents()) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const before = await laidOut(canvasElement);
    const first = canvas.getByRole("button", { name: "II. The Open Road" });
    const page = first.closest("article")?.parentElement as HTMLElement;
    const shown = page.getBoundingClientRect();
    const off = canvas
      .getAllByRole("button", { name: /^Part / })
      .find((b) => b.getBoundingClientRect().left >= shown.right);
    if (!off) throw new Error("the contents fit one page");
    off.focus();
    await waitFor(() =>
      expect(pageNumber(canvasElement)).toBeGreaterThan(before),
    );
    await expect(page.scrollLeft % page.clientWidth).toBe(0);
    const at = off.getBoundingClientRect();
    await expect(at.left).toBeGreaterThanOrEqual(shown.left);
    await expect(at.right).toBeLessThanOrEqual(shown.right);
  },
};

/** Edge taps turn the page; the page number follows. A click leaves no focus tint behind. */
export const TurnPage: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const before = await laidOut(canvasElement);
    const next = canvas.getByRole("button", { name: "Next page" });
    await userEvent.click(next);
    await waitFor(() => expect(pageNumber(canvasElement)).toBe(before + 1));
    await expect(next).not.toHaveFocus();
    const bar = canvas.getByRole("progressbar", { name: "Book progress" });
    await expect(Number(bar.getAttribute("aria-valuenow"))).toBeGreaterThan(0);
  },
};

/**
 * Swipes turn the page from anywhere: one page for a swipe on an edge (not two, the swipe
 * and then a tap), one for a swipe from an edge into the middle. A touch that moved gets
 * no click, and the next tap still counts.
 */
export const Swipe: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const before = await laidOut(canvasElement);
    const edge = canvas.getByRole("button", { name: "Next page" });
    const r = edge.getBoundingClientRect();
    const y = r.top + r.height / 2;
    await userEvent.pointer([
      { keys: "[TouchA>]", target: edge, coords: { x: r.right - 10, y } },
      { pointerName: "TouchA", target: edge, coords: { x: r.left + 10, y } },
      { keys: "[/TouchA]", target: edge, coords: { x: r.left + 10, y } },
    ]);
    await waitFor(() => expect(pageNumber(canvasElement)).toBe(before + 1));
    await expect(pageNumber(canvasElement)).toBe(before + 1);

    const middle = canvas.getByRole("article");
    const touch = { pointerType: "touch", pointerId: 7, clientY: y };
    fireEvent.pointerDown(edge, { ...touch, clientX: r.right - 10 });
    fireEvent.pointerUp(middle, { ...touch, clientX: r.left - 60 });
    await waitFor(() => expect(pageNumber(canvasElement)).toBe(before + 2));

    await userEvent.click(middle);
    await expect(
      canvas.getByRole("button", { name: "Back to the book" }),
    ).toBeVisible();
  },
};

/** A mouse drag selects text: it neither turns the page nor shows the controls. */
export const SelectText: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await laidOut(canvasElement);
    const page = canvas.getByRole("article").parentElement;
    const before = page?.scrollLeft;
    const text = block(canvasElement, 2);
    // What a drag across a line sends: pointer down and up 120 px apart, a selection,
    // then the click.
    const r = text.getBoundingClientRect();
    const mouse = { pointerType: "mouse", clientY: r.top + 10 };
    // Leftwards, which as a swipe would turn to the next page.
    const x = r.left + r.width / 2 + 60;
    fireEvent.pointerDown(text, { ...mouse, clientX: x });
    getSelection()?.selectAllChildren(text);
    fireEvent.pointerUp(text, { ...mouse, clientX: x - 120 });
    fireEvent.click(text);
    await expect(getSelection()?.isCollapsed).toBe(false);
    await expect(page?.scrollLeft).toBe(before);
    await expect(
      canvas.queryByRole("button", { name: "Back to the book" }),
    ).toBeNull();
  },
};

export const Scrolling: Story = { beforeEach: settings({ layout: "scroll" }) };

/** The chapter buttons in scroll mode change the chapter without opening the controls. */
export const ScrollingNextChapter: Story = {
  beforeEach: settings({ layout: "scroll" }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await laidOut(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Next chapter ›" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: /^II\./, level: 2 }),
    ).toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Back to the book" }),
    ).toBeNull();
  },
};

const id = (i: number) => mockBook.content[i]?.id ?? "";
const bookmarked = (b: MockBook, i: number, ms: number | null): MockBook => ({
  ...b,
  bookmarks: [{ id: "1", blockId: id(i), ms, note: null, createdAt: 0 }],
});

/** The bookmark control in the top bar: filled on a marked place; a tap unmarks it, another marks it again. */
export const BookmarkedPlace: Story = {
  args: { client: client(bookmarked(book({ index: 2 }), 2, null)) },
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    const mark = canvas.getByRole("button", { name: "Bookmark" });
    await expect(mark).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(mark);
    await waitFor(() => expect(mark).toHaveAttribute("aria-pressed", "false"));
    await userEvent.click(mark);
    await waitFor(() => expect(mark).toHaveAttribute("aria-pressed", "true"));
  },
};

// Answers after 100 ms, as over the network.
const added = fn(async (_: string, b: object) => {
  await new Promise((r) => setTimeout(r, 100));
  return {
    id: "9",
    blockId: "",
    ms: null,
    note: null,
    createdAt: 0,
    ...b,
  };
});
const removed = fn(async () => {
  await new Promise((r) => setTimeout(r, 100));
});
/**
 * In the player, the bookmark keeps the playhead with its block. A double tap is two taps,
 * each on what the one before left: marked once, then unmarked.
 */
export const BookmarkWhileListening: Story = {
  args: {
    mode: "listen",
    client: {
      ...client(book({ index: 2, ms: start(2) + 500, mode: "listen" })),
      addBookmark: added,
      removeBookmark: removed,
    },
  },
  beforeEach: () => {
    added.mockClear();
    removed.mockClear();
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const mark = await canvas.findByRole("button", { name: "Bookmark" });
    await expect(mark).toHaveAttribute("aria-pressed", "false");
    await expectPlayhead(start(2) + 500);
    await userEvent.dblClick(mark);
    await waitFor(() => expect(removed).toHaveBeenCalledOnce());
    await expect(added).toHaveBeenCalledOnce();
    await waitFor(() => expect(mark).toHaveAttribute("aria-pressed", "false"));
    const [, sent] = added.mock.calls[0] ?? [];
    await expect(sent).toEqual({
      blockId: id(2),
      ms: expect.closeTo(start(2) + 500, -3),
    });
  },
};

/**
 * Listening before there's a map: the place is the playhead, not the block the reader was
 * at. A bookmark at 1:00 isn't here at 6:40, and a tap marks 6:40 without a block.
 */
export const BookmarkListeningWithoutMap: Story = {
  args: {
    mode: "listen",
    client: {
      ...client({
        ...bookmarked(
          book({ index: 2, ms: 400_000, mode: "listen" }),
          2,
          60_000,
        ),
        map: null,
      }),
      addBookmark: added,
    },
  },
  beforeEach: () => {
    added.mockClear();
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const mark = await canvas.findByRole("button", { name: "Bookmark" });
    await expectPlayhead(400_000);
    await expect(mark).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(mark);
    await waitFor(() => expect(mark).toHaveAttribute("aria-pressed", "true"));
    await expect(added.mock.calls[0]?.[1]).toEqual({
      blockId: "",
      ms: expect.closeTo(400_000, -3),
    });
  },
};

/** A bookmark set while listening, opened in Listen: at the time it was set. */
export const OpensAtBookmarkListening: Story = {
  args: { mode: "listen", block: id(13), ms: start(13) + 2000 },
  play: async () => expectPlayhead(start(13) + 2000),
};

/** A bookmark set while reading, opened in Listen: from its paragraph, with the lead-in. */
export const OpensAtBookmarkReadInListen: Story = {
  args: { mode: "listen", block: id(17) },
  play: async () => expectPlayhead(start(17) - 1500),
};

/** The player, tinted from the cover (light; the toolbar switches theme). */
export const Listen: Story = { args: { mode: "listen" } };

export const ListenDark: Story = {
  args: { mode: "listen" },
  globals: { theme: "dark" },
};

/** No cover in the files: the generated cover, and the neutral tint. */
export const ListenNoCover: Story = {
  args: { mode: "listen", client: client(noCover(book({ index: 2 }))) },
};

export const ListenNoCoverDark: Story = {
  ...ListenNoCover,
  globals: { theme: "dark" },
};

const longNow = (b: MockBook): MockBook => ({
  ...b,
  content: b.content.map((c, i) =>
    i === 2
      ? {
          ...c,
          text: Array(6)
            .fill("the Mole bolted down the meadow and along the hedge")
            .join(", and "),
        }
      : c,
  ),
});

/** A window of `width` × `height` around the player: its `fullscreen-safe` box fills it. */
const sized =
  (width: number, height: number): Story["decorators"] =>
  (Story) => (
    <div style={{ transform: "translateZ(0)", width, height }}>
      <Story />
    </div>
  );
const phone = sized(390, 844);
const bigWindow = sized(1440, 900);

/** A long "now" sentence on a phone: all of it shows, and the transport stays on screen. */
export const ListenLongSentence: Story = {
  args: { mode: "listen", client: client(longNow(book({ index: 2 }))) },
  decorators: phone,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const now = await canvas.findByTitle("Read from here");
    await expect(now.querySelector("mark")?.textContent).toMatch(/hedge$/);
    // Not cut: the button shows its whole text (its box may scroll).
    // (1 px: the italic face's descent can poke out of the last line.)
    await expect(now.scrollHeight).toBeLessThanOrEqual(now.clientHeight + 1);
    const play = canvas.getByRole("button", { name: /^(Play|Pause)$/ });
    await expect(play.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      canvasElement.firstElementChild?.getBoundingClientRect().bottom ?? 0,
    );
  },
};

/** The sentence changes from a long one to a short one: its box and the controls stay put. */
export const ListenSteady: Story = {
  args: { mode: "listen", client: client(longNow(book({ index: 2 }))) },
  decorators: phone,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const sentence = () => canvasElement.querySelector("mark")?.textContent;
    await canvas.findByTitle("Read from here");
    const long = sentence();
    // Where the sentence's box and the controls are: none of it may move.
    const layout = () => {
      const box = canvas.getByTitle("Read from here").parentElement;
      const play = canvas.getByRole("button", { name: /^(Play|Pause)$/ });
      const { top, height } = box?.getBoundingClientRect() ?? {};
      return [top, height, play.getBoundingClientRect().top];
    };
    const before = layout();
    // The long sentence takes about 25 s: 30 s on is always a later one.
    await userEvent.click(
      canvas.getByRole("button", { name: "Forward 30 seconds" }),
    );
    await waitFor(() => expect(sentence()).not.toBe(long));
    await expect(layout()).toEqual(before);
    // The new sentence is scrolled to: it starts inside the box.
    const box = canvas.getByTitle("Read from here").parentElement;
    await waitFor(() => {
      const mark = canvasElement.querySelector("mark")?.getBoundingClientRect();
      const { top = 0, bottom = 0 } = box?.getBoundingClientRect() ?? {};
      expect(mark?.top).toBeGreaterThanOrEqual(top);
      expect(mark?.top).toBeLessThan(bottom - 40);
    });
  },
};

/** A big window: a smaller cover, and a column of ten lines in larger type, the sentence in the muted paragraphs around it. */
export const ListenWide: Story = {
  args: { mode: "listen" },
  decorators: bigWindow,
  play: async ({ canvasElement }) => {
    const now = await within(canvasElement).findByTitle("Read from here");
    const mark = now.querySelector("mark");
    await expect(mark).toBeVisible();
    // More than the sentence shows, at a readable measure; the button's name is the sentence.
    await expect(now.firstElementChild).toBeVisible();
    await expect(now).toHaveAccessibleName(mark?.textContent?.trim() ?? "");
    await expect(now.getBoundingClientRect().width).toBeLessThan(900);
  },
};

export const ListenWideDark: Story = {
  ...ListenWide,
  globals: { theme: "dark" },
};

/** Block `i` of `b`'s map marked skipped: the narrator leaves out some of it (abridged). */
const skipped = (b: MockBook, i: number): MockBook => ({
  ...b,
  map: b.map && {
    ...b.map,
    blocks: b.map.blocks.map((x, j) => (j === i ? { ...x, skipped: true } : x)),
  },
});

/**
 * In a skipped paragraph (12, guessed between anchors 10 and 16), where the narrator is isn't
 * known, so no sentence is marked as the one read: a phone shows the paragraph from its opening.
 */
export const ListenSkipped: Story = {
  args: {
    mode: "listen",
    client: client(
      skipped(book({ index: 12, ms: start(12) + 2000, mode: "listen" }), 12),
    ),
  },
  decorators: phone,
  play: async ({ canvasElement }) => {
    const now = await within(canvasElement).findByTitle("Read from here");
    await expect(now.querySelector("mark")).toBeNull();
    const text = mockBook.content[12]?.text ?? "";
    await expect(now).toHaveAccessibleName(text.trim());
    // Its opening is in view, at the top of the box.
    const box = now.parentElement?.getBoundingClientRect();
    const opening = now.querySelector("span:not([aria-hidden])");
    await waitFor(() =>
      expect(opening?.getBoundingClientRect().top).toBeLessThan(
        (box?.top ?? 0) + 40,
      ),
    );
  },
};

/**
 * Chapter II with two pictures (docs/ux.md, "Pictures while listening"): 11, named by its
 * caption 12 ("Fig. 1. …"), shows from 10; 13, named by its alt text, from 12
 * through 15; at 16 the narrator is past both.
 */
const withPictures = (b: MockBook): MockBook => ({
  ...b,
  content: b.content.map((c, i): ContentBlock => {
    if (i === 12)
      return { ...c, text: "Fig. 1. The river bank, from the meadow." };
    if (i === 13)
      return {
        ...c,
        kind: "image",
        href: "img/mole.svg",
        text: "The Mole by the river.",
      };
    return c;
  }),
});
const pictures = (index: number) =>
  client(withPictures(book({ index, mode: "listen" })));

/**
 * The narrator reaches a picture: a card under the title, named by its caption, which never
 * covers the controls. Show puts the picture in the cover's place, the cover by the title.
 */
export const ListenPicture: Story = {
  args: { mode: "listen", client: pictures(11) },
  decorators: phone,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const show = await canvas.findByRole("button", { name: "Show" });
    const card = show.parentElement as HTMLElement;
    // Once it has slid in.
    await waitFor(() =>
      expect(
        within(card).getByText("Fig. 1. The river bank, from the meadow."),
      ).toBeVisible(),
    );
    const play = canvas.getByRole("button", { name: /^(Play|Pause)$/ });
    await expect(card.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      canvas.getByTitle("Read from here").getBoundingClientRect().top,
    );
    await expect(play).toBeVisible();
    // Said once, politely.
    await expect(
      canvasElement.querySelector("[aria-live=polite]"),
    ).toHaveTextContent("Picture: Fig. 1. The river bank, from the meadow.");
    await userEvent.click(show);
    await expect(
      canvas.getByRole("button", {
        name: "Open the picture full screen: Fig. 1. The river bank, from the meadow.",
      }),
    ).toHaveFocus();
    await expect(canvas.queryByRole("button", { name: "Show" })).toBeNull();
  },
};

/** Without a tap on Show, the picture takes the cover's place after a few seconds. */
export const ListenPictureOnItsOwn: Story = {
  args: { mode: "listen", client: pictures(11) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Show" });
    await canvas.findByRole(
      "button",
      { name: /^Open the picture full screen/ },
      { timeout: 6000 },
    );
  },
};

/** Big window: the card under the title, in the wide column. */
export const ListenPictureWide: Story = {
  args: { mode: "listen", client: pictures(11) },
  decorators: bigWindow,
};

/**
 * Past the picture, the cover is back with a Picture button until the chapter ends. It opens
 * the picture full screen: the chapter's others a step away, the mini player below, Esc
 * closes it and the audio plays on.
 */
export const ListenPicturePassed: Story = {
  args: { mode: "listen", client: pictures(16) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const body = within(canvasElement.ownerDocument.body);
    await expect(canvas.queryByRole("button", { name: "Show" })).toBeNull();
    const button = await canvas.findByRole("button", { name: "Picture" });
    await userEvent.click(button);
    const view = within(
      await body.findByRole("dialog", {
        name: "Picture 2 of 2 in this chapter",
      }),
    );
    await expect(view.getByText("The Mole by the river.")).toBeVisible();
    // The keys work at once: the picture has focus, and ← goes to the one before.
    await waitFor(() => expect(view.getByRole("application")).toHaveFocus());
    await userEvent.keyboard("{ArrowLeft}");
    await body.findByRole("dialog", { name: "Picture 1 of 2 in this chapter" });
    await expect(view.getByRole("application")).toHaveFocus();
    await expect(
      view.getByRole("button", { name: /^Open the player/ }),
    ).toBeVisible();
    const pause = view.getByRole("button", { name: /^(Play|Pause)$/ });
    const playing = pause.getAttribute("aria-label");
    await userEvent.click(view.getByRole("button", { name: "Zoom in" }));
    await expect(view.getByRole("button", { name: "Zoom out" })).toBeEnabled();
    await userEvent.click(view.getByRole("button", { name: "Next picture" }));
    await body.findByRole("dialog", { name: "Picture 2 of 2 in this chapter" });
    await expect(view.getByRole("button", { name: "Zoom out" })).toBeDisabled();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(body.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(button).toHaveFocus());
    // The picture didn't stop or start the narrator.
    await expect(
      canvas.getByRole("button", { name: /^(Play|Pause)$/ }),
    ).toHaveAttribute("aria-label", playing);
  },
};

/** On the lock screen, the picture is the artwork while the narrator is at it, then the cover. */
export const ListenPictureLockScreen: Story = {
  args: { mode: "listen", client: pictures(11) },
  play: async ({ canvasElement }) => {
    await within(canvasElement).findByRole("button", { name: "Show" });
    const artwork = () => navigator.mediaSession.metadata?.artwork[0]?.src;
    const picture = mockClient().assetUrl("willows", "img/river.svg");
    await waitFor(() => expect(artwork()).toBe(picture));
    current?.player.seek(start(16));
    await waitFor(() => expect(artwork()).not.toBe(picture));
    await expect(artwork()).toBe(mockClient().coverUrl("willows", "c", "grid"));
  },
};

/** A swipe down on the full-screen picture closes it. */
export const ListenPictureSwipeDown: Story = {
  args: { mode: "listen", client: pictures(16) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Picture" }),
    );
    const picture = await body.findByRole("application");
    const r = picture.getBoundingClientRect();
    const x = r.left + r.width / 2;
    await userEvent.pointer([
      { keys: "[TouchA>]", target: picture, coords: { x, y: r.top + 20 } },
      { pointerName: "TouchA", target: picture, coords: { x, y: r.top + 200 } },
      { keys: "[/TouchA]", target: picture, coords: { x, y: r.top + 200 } },
    ]);
    await waitFor(() => expect(body.queryByRole("dialog")).toBeNull());
  },
};

/** After a pinch, the finger left on the picture pans or rests: it doesn't swipe it closed. */
export const ListenPicturePinch: Story = {
  args: { mode: "listen", client: pictures(16) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Picture" }),
    );
    const picture = await body.findByRole("application");
    const r = picture.getBoundingClientRect();
    const y = r.top + 40;
    const [a, b] = [r.left + r.width / 2 - 60, r.left + r.width / 2 + 60];
    await userEvent.pointer([
      { keys: "[TouchA>]", target: picture, coords: { x: a, y } },
      { keys: "[TouchB>]", target: picture, coords: { x: b, y } },
      // Pinched in: as small as it goes, still fitted.
      { pointerName: "TouchB", target: picture, coords: { x: b - 40, y } },
      { keys: "[/TouchB]", target: picture, coords: { x: b - 40, y } },
      { pointerName: "TouchA", target: picture, coords: { x: a, y: y + 200 } },
      { keys: "[/TouchA]", target: picture, coords: { x: a, y: y + 200 } },
    ]);
    // Still open (a closing one stays a moment, to animate out).
    await expect(body.getByRole("dialog")).toHaveAttribute(
      "data-state",
      "open",
    );
  },
};

/**
 * Seen, closed when the narrator moves on and back: the card comes first again. And focus
 * whose opener is gone (the picture went back to the cover while open) goes to Play/Pause.
 */
export const ListenPictureAgain: Story = {
  args: { mode: "listen", client: pictures(11) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByRole("button", { name: "Show" }));
    await userEvent.click(
      canvas.getByRole("button", { name: /^Open the picture full screen/ }),
    );
    await body.findByRole("dialog");
    current?.player.seek(start(16));
    await waitFor(() =>
      expect(
        canvas.queryByRole("button", { name: /^Open the picture full screen/ }),
      ).toBeNull(),
    );
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(body.queryByRole("dialog")).toBeNull());
    await waitFor(() =>
      expect(
        canvas.getByRole("button", { name: /^(Play|Pause)$/ }),
      ).toHaveFocus(),
    );
    current?.player.seek(start(11));
    await canvas.findByRole("button", { name: "Show" });
  },
};

/** A guessed paragraph that isn't skipped (most of a fully narrated book) keeps its sentence. */
export const ListenGuessed: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 12, ms: start(12) + 2000, mode: "listen" })),
  },
  decorators: phone,
  play: async ({ canvasElement }) => {
    const now = await within(canvasElement).findByTitle("Read from here");
    await expect(now.querySelector("mark")).toBeVisible();
  },
};

/** The same on a big window: the whole paragraph in the column, none of it marked. */
export const ListenWideSkipped: Story = {
  ...ListenSkipped,
  decorators: bigWindow,
  play: async ({ canvasElement }) => {
    const now = await within(canvasElement).findByTitle("Read from here");
    await expect(now.querySelector("mark")).toBeNull();
    await expect(now).toHaveTextContent(mockBook.content[12]?.text ?? "");
  },
};

/** On a big window too, the box and the controls stay put as the sentence moves. */
export const ListenWideSteady: Story = {
  ...ListenSteady,
  decorators: bigWindow,
};

/** Into the next paragraph on a big window: it scrolls up into place, it never jumps. */
export const ListenWideNextParagraph: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 2, ms: start(3) - 3000, mode: "listen" })),
  },
  decorators: bigWindow,
  play: async ({ canvasElement }) => {
    const now = await within(canvasElement).findByTitle("Read from here");
    const next = mockBook.content[3]?.text ?? "";
    const reading = () => now.querySelector("mark")?.textContent ?? "";
    // The next paragraph's place on screen: the column's last part, then the middle one.
    const top = () =>
      [...now.children]
        .find((c) => c.textContent === next)
        ?.getBoundingClientRect().top ?? 0;
    await waitFor(() => expect(reading()).not.toBe(""));
    await expect(next.startsWith(reading())).toBe(false);
    // Where it was on the last frame, and where it is the moment the narrator gets to it.
    let last = top();
    let frame = requestAnimationFrame(function sample() {
      last = top();
      frame = requestAnimationFrame(sample);
    });
    const moved = await new Promise<number>((resolve) =>
      new MutationObserver((_, o) => {
        if (!next.startsWith(reading())) return;
        o.disconnect();
        resolve(top() - last);
      }).observe(now, { subtree: true, childList: true, characterData: true }),
    );
    cancelAnimationFrame(frame);
    await expect(Math.abs(moved)).toBeLessThan(2);
  },
};

/** The sentence being read now opens the reader at it. */
export const NowOpensReader: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 2, ms: start(2) + 500, mode: "listen" })),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByTitle("Read from here"));
    await expect(
      await canvas.findByRole("article", { name: "Book text" }),
    ).toBeInTheDocument();
  },
};

/** Playing, 4 s before chapter I ends, with the sleep timer set to the end of the chapter. */
const nearChapterEnd = {
  mode: "listen" as const,
  client: client(book({ index: 9, ms: start(10) - 4000, mode: "listen" })),
};
async function sleepAtChapterEnd(root: HTMLElement) {
  const canvas = within(root);
  const sleep = await canvas.findByRole("button", { name: /^Sleep timer/ });
  for (let i = 0; i < 4; i++) await userEvent.click(sleep);
  await expect(sleep).toHaveAccessibleName(/end of chapter/);
  // Opening in Listen plays.
  await canvas.findByRole("button", { name: "Pause" }, { timeout: 4000 });
  return { canvas, sleep };
}

/** Reading along keeps the sleep timer: the narrator still stops at the chapter's end. */
export const SleepWhileReadingAlong: Story = {
  beforeEach: settings({ follow: true }),
  args: nearChapterEnd,
  play: async ({ canvasElement }) => {
    const { canvas } = await sleepAtChapterEnd(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Read" }));
    await waitFor(() => expect(audio().paused).toBe(true), { timeout: 8000 });
    await expect(playhead()).toBeGreaterThan(start(10) - 1500);
  },
};

/** The sleep timer set to the end of the chapter pauses there. */
export const SleepAtChapterEnd: Story = {
  args: nearChapterEnd,
  play: async ({ canvasElement }) => {
    const { canvas, sleep } = await sleepAtChapterEnd(canvasElement);
    await canvas.findByRole("button", { name: "Play" }, { timeout: 8000 });
    await expect(playhead()).toBeGreaterThan(start(10) - 1500);
    await expect(sleep).toHaveAccessibleName(/^Sleep timer off/);
  },
};

/** Taps Listen; then the bar says `status`, or there's no bar. */
async function switchToListen(root: HTMLElement, status?: string) {
  const canvas = await showControls(root);
  await userEvent.click(
    canvas.getByRole("button", { name: "Listen from here" }),
  );
  if (status)
    await expect(await canvas.findByRole("status")).toHaveTextContent(status);
  else await expect(canvas.queryByRole("status")).toBeNull();
  return canvas;
}

/** Read → Listen on a sure block: 1.5 s before it, no bar. */
export const SwitchAnchored: Story = {
  play: async ({ canvasElement }) => {
    const canvas = await switchToListen(canvasElement);
    await expectPlayhead(start(2) - 1500);
    await expect(canvas.getByRole("button", { name: "Read" })).toBeVisible();
  },
};

/** The tap that shows the controls doesn't pick a paragraph: Listen starts at the reading line. */
export const TapListensFromReadingLine: Story = {
  beforeEach: settings({ layout: "scroll" }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await laidOut(canvasElement);
    const third = block(canvasElement, 3);
    // The tap only shows the controls; it doesn't pick the paragraph.
    await userEvent.click(third);
    await userEvent.click(
      canvas.getByRole("button", { name: "Listen from here" }),
    );
    await expectPlayhead(start(2) - 1500);
  },
};

/** Read → Listen on a close match: starts early, the bar offers one-block nudges. */
export const SwitchGuessed: Story = {
  args: { client: client(book({ index: 5 })) },
  play: async ({ canvasElement }) => {
    const canvas = await switchToListen(
      canvasElement,
      "Close match. Started a few seconds early.",
    );
    // Early, but no earlier than the sure block before it.
    await waitFor(() => expect(playhead()).toBeGreaterThan(start(4)));
    await expect(playhead()).toBeLessThan(start(5) - 1000);
    await userEvent.click(canvas.getByRole("button", { name: "Later ›" }));
    await expectPlayhead(start(6) - 1500);
  },
};

/** Read → Listen where sync hasn't reached: starts at the last sure block. */
export const SwitchUnresolved: Story = {
  args: { client: client(book({ index: 21 })) },
  play: async ({ canvasElement }) => {
    await switchToListen(
      canvasElement,
      "This part isn't synced yet. Started at the last sure point.",
    );
    await expectPlayhead(start(19) - 1500);
  },
};

async function switchToRead(root: HTMLElement) {
  const canvas = within(root);
  await userEvent.click(await canvas.findByRole("button", { name: "Read" }));
  await expect(audio().paused).toBe(true);
  return canvas;
}

/** Listen → Read on a sure block: audio pauses, one paragraph gets the wash. */
export const LandingAnchored: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 2, ms: start(2) + 3000, mode: "listen" })),
  },
  play: async ({ canvasElement }) => {
    await switchToRead(canvasElement);
    const washed = canvasElement.querySelectorAll("[data-land]");
    await expect([...washed].map((e) => e.getAttribute("data-i"))).toEqual([
      "2",
    ]);
    await expect(washed[0]).toHaveAttribute("data-land", "anchored");
  },
};

/** Listen → Read on a close match: a wider wash over the error range, and the bar. */
export const LandingGuessed: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 13, ms: start(13) + 2000, mode: "listen" })),
  },
  play: async ({ canvasElement }) => {
    const canvas = await switchToRead(canvasElement);
    const washed = canvasElement.querySelectorAll('[data-land="guessed"]');
    await expect(washed.length).toBeGreaterThan(1);
    await expect(await canvas.findByRole("status")).toHaveTextContent(
      "Close match.",
    );
    await userEvent.click(canvas.getByRole("button", { name: "Later ›" }));
    await expect(
      canvasElement.querySelector('[data-land="anchored"]'),
    ).toHaveAttribute("data-i", "14");
  },
};

/** Listen → Read past the synced part: lands at the last sure block. */
export const LandingUnresolved: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 19, ms: start(19) + 30_000, mode: "listen" })),
  },
  play: async ({ canvasElement }) => {
    const canvas = await switchToRead(canvasElement);
    await expect(canvasElement.querySelector("[data-land]")).toHaveAttribute(
      "data-i",
      "19",
    );
    await expect(await canvas.findByRole("status")).toHaveTextContent(
      "Synced up to here. The narrator is a little further on.",
    );
  },
};

/** Plays, then switches to Read with "Keep playing while I read" on. */
async function followAlong(root: HTMLElement) {
  const canvas = within(root);
  const play = await canvas.findByRole("button", { name: /^(Play|Pause)$/ });
  if (play.getAttribute("aria-label") === "Play") await userEvent.click(play);
  await canvas.findByRole("button", { name: "Pause" }, { timeout: 4000 });
  // "Pause" shows while the file still loads; wait for the element itself to play.
  await waitFor(() => expect(audio().paused).toBe(false), { timeout: 4000 });
  await userEvent.click(canvas.getByRole("button", { name: "Read" }));
  await canvas.findByRole("button", { name: /^Open the player/ });
  return canvas;
}

const BACK = /^Back to the narrator · p\. \d+$/;
const PLAY_FROM = /^Play from here: /;
const controls = (canvas: ReturnType<typeof within>) =>
  canvas.queryByRole("dialog", { name: "Reading controls" });

/** "Keep playing while I read": the mini player; paging by hand stops following. */
export const FollowAlong: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    // The mini player replaces the page number and the page's progress bar, and sits
    // under the text rather than over it.
    await expect(canvas.queryByRole("progressbar")).toBeNull();
    const page = canvas.getByRole("article").parentElement;
    const mini = canvas.getByRole("button", { name: /^Open the player/ });
    await expect(page?.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      mini.getBoundingClientRect().top,
    );
    await expect(canvasElement.querySelector("[data-page-number]")).toBeNull();
    await expect(audio().paused).toBe(false);
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    const back = await canvas.findByRole("button", { name: BACK });
    await userEvent.click(back);
    await expect(canvas.queryByRole("button", { name: BACK })).toBeNull();
  },
};

/** After the switch, the landing wash fades into the narrator's wash, not to nothing. */
export const NarratorWashAfterSwitch: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    await followAlong(canvasElement);
    const b = await waitFor(() => {
      const el = canvasElement.querySelector<HTMLElement>("[data-narrator]");
      expect(el).toHaveAttribute("data-land");
      return el as HTMLElement;
    });
    for (const a of b.getAnimations()) a.finish();
    // The narrator's wash, on a block with no landing.
    const wash = probeBackground(b.parentElement ?? b, {
      block: "",
      narrator: "",
    });
    await expect(getComputedStyle(b).backgroundColor).toBe(wash);
  },
};

/**
 * Paragraphs that run across page breaks: "Back to the narrator" appearing after a turn by
 * hand doesn't change the page's height, so the page stays where it was turned to.
 */
export const FollowAlongPageHolds: Story = {
  beforeEach: settings({ follow: true }),
  args: {
    mode: "listen",
    client: client({
      ...book({ index: 2 }),
      content: mockBook.content.map((b) =>
        b.kind === "paragraph"
          ? { ...b, text: Array(10).fill(b.text).join(" ") }
          : b,
      ),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    const page = canvas.getByRole("article").parentElement;
    if (!page) throw new Error("no page");
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    const turned = page.scrollLeft;
    await canvas.findByRole("button", { name: BACK });
    await new Promise((r) => setTimeout(r, 300));
    await expect(page.scrollLeft).toBe(turned);
  },
};

/** With the controls open, the mini player behind them is out of reach too. */
export const ControlsOverMiniPlayer: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Show controls" }),
    );
    await expect(
      canvas
        .getByRole("button", { name: /^Open the player/ })
        .closest("[inert]"),
    ).not.toBeNull();
    // The keyboard path opens the controls without picking a paragraph.
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
  },
};

/** Pausing in the mini player keeps it up, so play resumes from it. */
export const MiniPlayerPause: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Pause" }));
    await waitFor(() => expect(audio().paused).toBe(true));
    await userEvent.click(canvas.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(audio().paused).toBe(false));
    await expect(
      canvas.getByRole("button", { name: /^Open the player/ }),
    ).toBeVisible();
  },
};

/** A pick doesn't outlive a page turn. */
export const PickClearsOnTurn: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(block(canvasElement, 3));
    await canvas.findByRole("button", { name: PLAY_FROM });
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    await expect(canvas.queryByRole("button", { name: PLAY_FROM })).toBeNull();
  },
};

/** Nor does it outlive the page turning on its own, following the narrator. */
export const PickClearsOnFollow: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(block(canvasElement, 3));
    await canvas.findByRole("button", { name: PLAY_FROM });
    const page = canvas.getByRole("article").parentElement;
    const before = page?.scrollLeft;
    current?.player.seek(start(9));
    await waitFor(() => expect(page?.scrollLeft).not.toBe(before));
    await expect(canvas.queryByRole("button", { name: PLAY_FROM })).toBeNull();
  },
};

/** The mini player opens the full player. */
export const MiniPlayerOpensPlayer: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: /^Open the player/ }),
    );
    await expect(
      await canvas.findByRole("button", { name: /^Sleep timer/ }),
    ).toBeInTheDocument();
  },
};

/**
 * Follow-along taps: a paragraph is picked and offers "Play from here"; another tap moves
 * the pick; a second tap on the picked one opens the controls instead.
 */
export const PickParagraph: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(block(canvasElement, 3));
    await expect(block(canvasElement, 3)).toHaveAttribute("data-picked");
    // The pill names the paragraph it plays from, and the pick is announced.
    await expect(
      canvas.getByRole("button", {
        name: "Play from here: Something up above was calling him…",
      }),
    ).toBeVisible();
    await expect(
      canvasElement.querySelector("[aria-live=polite]"),
    ).toHaveTextContent(
      "Picked the paragraph “Something up above was calling him…”",
    );
    await expect(controls(canvas)).toBeNull();
    await userEvent.click(block(canvasElement, 4));
    await expect(block(canvasElement, 3)).not.toHaveAttribute("data-picked");
    await expect(block(canvasElement, 4)).toHaveAttribute("data-picked");
    await userEvent.click(block(canvasElement, 4));
    await expect(controls(canvas)).not.toBeNull();
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
  },
};

/** "Play from here" moves the narrator to the picked paragraph. */
export const PlayFromHere: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(block(canvasElement, 6));
    await userEvent.click(canvas.getByRole("button", { name: PLAY_FROM }));
    await expectPlayhead(start(6) - 1500);
    await expect(canvas.queryByRole("button", { name: PLAY_FROM })).toBeNull();
  },
};

/** Follow-along: a tap off the text opens the controls; an edge tap still turns the page. */
export const FollowAlongTaps: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    await canvas.findByRole("button", { name: BACK });
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
    await expect(controls(canvas)).toBeNull();
    await userEvent.click(canvas.getByRole("article"));
    await expect(controls(canvas)).not.toBeNull();
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
  },
};

/**
 * Outside follow-along, a tap on a paragraph opens the controls and never picks it. Focus
 * goes to the controls, not to Back, so Back shows no focus ring after a tap.
 */
export const TapOutsideFollowAlong: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("article", { name: "Book text" });
    await userEvent.click(block(canvasElement, 3));
    await expect(controls(canvas)).toHaveFocus();
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
    await expect(canvas.queryByRole("button", { name: PLAY_FROM })).toBeNull();
    // No search yet, so no dead button for it.
    await expect(canvas.queryByRole("button", { name: "Search" })).toBeNull();
  },
};

/** "Play from here" while paused starts playing from the picked paragraph. */
export const PlayFromHereWhilePaused: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Pause" }));
    await waitFor(() => expect(audio().paused).toBe(true));
    await userEvent.click(block(canvasElement, 6));
    await userEvent.click(canvas.getByRole("button", { name: PLAY_FROM }));
    await expectPlayhead(start(6) - 1500);
    await waitFor(() => expect(audio().paused).toBe(false));
  },
};

/** Narrating chapter III, which ends in paragraphs that aren't synced yet (20–22). */
const inChapterThree = {
  mode: "listen" as const,
  client: client(book({ index: 17, mode: "listen" })),
};

/** "Play from here" on a paragraph not synced yet starts at the last sure point, and says so. */
export const PlayFromHereUnsynced: Story = {
  beforeEach: settings({ follow: true }),
  args: inChapterThree,
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(block(canvasElement, 21));
    await userEvent.click(canvas.getByRole("button", { name: PLAY_FROM }));
    await expect(await canvas.findByRole("status")).toHaveTextContent(
      "This part isn't synced yet. Started at the last sure point.",
    );
    await expectPlayhead(start(19) - 1500);
  },
};

/** With nothing synced before a paragraph, tapping it offers no "Play from here". */
export const PlayFromHereNothingSynced: Story = {
  beforeEach: settings({ follow: true }),
  args: {
    mode: "listen",
    client: client({
      ...book({ index: 2, mode: "listen" }),
      map: {
        anchors: mockBook.map?.anchors ?? [],
        blocks: blocks.map((b, i) =>
          i < 2 ? { ...b, state: "unresolved", startMs: null } : b,
        ),
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(block(canvasElement, 1));
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
    await expect(canvas.queryByRole("button", { name: PLAY_FROM })).toBeNull();
    // It's a plain tap instead: the controls.
    await expect(controls(canvas)).not.toBeNull();
  },
};

/** ‹¶ is off on the first synced paragraph, ¶› on the last. */
export const ParagraphEnds: Story = {
  beforeEach: settings({ follow: true }),
  args: {
    mode: "listen",
    client: client(book({ index: 0, mode: "listen" })),
  },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    const prev = canvas.getByRole("button", { name: "Previous paragraph" });
    const next = canvas.getByRole("button", { name: "Next paragraph" });
    await expect(prev).toBeDisabled();
    await expect(next).toBeEnabled();
    current?.player.seek(start(19));
    await waitFor(() => expect(next).toBeDisabled());
    await expect(prev).toBeEnabled();
  },
};

/** Selecting text and swiping never pick a paragraph. */
export const SelectAndSwipeNeverPick: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    const text = block(canvasElement, 3);
    const r = text.getBoundingClientRect();
    const x = r.left + r.width / 2;
    const y = r.top + 10;
    // A mouse drag that selects.
    fireEvent.pointerDown(text, {
      pointerType: "mouse",
      clientX: x,
      clientY: y,
    });
    getSelection()?.selectAllChildren(text);
    fireEvent.pointerUp(text, {
      pointerType: "mouse",
      clientX: x - 120,
      clientY: y,
    });
    fireEvent.click(text);
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
    getSelection()?.removeAllRanges();
    // A swipe, then the click a touch can still send.
    const touch = { pointerType: "touch", pointerId: 7, clientY: y };
    fireEvent.pointerDown(text, { ...touch, clientX: x + 60 });
    fireEvent.pointerUp(text, { ...touch, clientX: x - 60 });
    fireEvent.click(text);
    await canvas.findByRole("button", { name: BACK });
    await expect(canvasElement.querySelector("[data-picked]")).toBeNull();
    await expect(canvas.queryByRole("button", { name: PLAY_FROM })).toBeNull();
  },
};

/** Paging into another chapter leaves the narrator's time left alone. */
export const TimeLeftFollowsNarrator: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    // Paused, so the time left holds still.
    await userEvent.click(canvas.getByRole("button", { name: "Pause" }));
    const mini = canvas.getByRole("button", { name: /^Open the player/ });
    const before = mini.getAttribute("aria-label");
    await userEvent.click(
      canvas.getByRole("button", { name: "Show controls" }),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Contents" }));
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(await body.findByRole("button", { name: /^III\./ }));
    await canvas.findByRole("heading", { name: /^III\./, level: 2 });
    await expect(mini).toHaveAttribute("aria-label", before);
  },
};

/** Back to the narrator and Play from here together fit above the mini player. */
export const TwoPills: Story = {
  beforeEach: settings({ follow: true }),
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = await followAlong(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    const back = await canvas.findByRole("button", { name: BACK });
    await userEvent.click(block(canvasElement, 6));
    const play = await canvas.findByRole("button", { name: PLAY_FROM });
    const page = canvas.getByRole("article").parentElement;
    const bottom = page?.getBoundingClientRect().bottom ?? 0;
    for (const pill of [back, play])
      await expect(pill.getBoundingClientRect().top).toBeGreaterThanOrEqual(
        bottom,
      );
  },
};

/** The sleep timer in minutes counts down in real time. */
export const SleepMinutes: Story = {
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const sleep = await canvas.findByRole("button", { name: /^Sleep timer/ });
    await userEvent.click(sleep);
    await expect(sleep).toHaveAccessibleName(
      /^Sleep timer, 15 min, 1[45]:\d\d left/,
    );
    const label = sleep.getAttribute("aria-label");
    await waitFor(
      () => expect(sleep.getAttribute("aria-label")).not.toBe(label),
      {
        timeout: 2500,
      },
    );
    await expect(sleep).toHaveAccessibleName(
      /^Sleep timer, 15 min, 14:5\d left/,
    );
  },
};

/** Aa in the player: text size and "Keep playing while I read" are reachable from Listen. */
export const PlayerSettings: Story = {
  args: { mode: "listen" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Reading settings" }),
    );
    const body = within(canvasElement.ownerDocument.body);
    const follow = await body.findByRole("switch", {
      name: /Keep playing while I read/,
    });
    await userEvent.click(follow);
    await expect(follow).toBeChecked();
  },
};

/** Past the synced part, the player shows no sentence rather than an old one. */
export const ListenUnsynced: Story = {
  args: {
    mode: "listen",
    client: client(book({ index: 19, ms: start(19) + 30_000, mode: "listen" })),
  },
  play: async ({ canvasElement }) => {
    const now = await within(canvasElement).findByTitle("Read from here");
    await expect(now).toHaveTextContent(/^$/);
  },
};

/** Opening in Listen where the reader left off reading goes through the switch. */
export const ListenFromReadPosition: Story = {
  args: { mode: "listen", client: client(book({ index: 5 })) },
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByRole("status"),
    ).toHaveTextContent("Close match. Started a few seconds early.");
    await waitFor(() => expect(playhead()).toBeLessThan(start(5) - 1000));
  },
};

/** Three files: plays across a boundary, and a seek during a file load keeps playing. */
export const AcrossFiles: Story = {
  args: (() => {
    // File 0 ends inside block 3, file 1 lasts 20 s, file 2 is the rest.
    const total = mockBook.detail.audioMs[0] ?? 0;
    const cut = start(3) + 4000;
    const audioMs = [cut, 20_000, total - cut - 20_000];
    const b = book({ index: 3, ms: cut - 1500, mode: "listen" });
    return {
      mode: "listen" as const,
      client: client({ ...b, detail: { ...b.detail, audioMs } }),
    };
  })(),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const cut = start(3) + 4000;
    await waitFor(
      () => {
        expect(current?.player.file).toBe(1);
        expect(playhead()).toBeGreaterThan(cut + 200);
      },
      { timeout: 5000 },
    );
    await expect(audio().paused).toBe(false);
    // Into file 2, and again while it loads.
    const from = current?.player.ms ?? 0;
    const forward = canvas.getByRole("button", { name: "Forward 30 seconds" });
    await userEvent.click(forward);
    await userEvent.click(forward);
    await waitFor(() => expect(current?.player.file).toBe(2));
    await expectPlayhead(from + 60_000);
    await waitFor(() => expect(audio().paused).toBe(false));
    await expect(canvas.getByRole("button", { name: "Pause" })).toBeVisible();
  },
};

/** The book opens at the speed it was last listened at, and a new speed is saved with it. */
export const SpeedPerBook: Story = {
  args: (() => {
    const savePosition = fn(async () => {});
    const b = book({ index: 3, mode: "listen", rate: 1.5 });
    return { mode: "listen" as const, client: { ...client(b), savePosition } };
  })(),
  play: async ({ args, canvasElement }) => {
    const speed = await within(canvasElement).findByRole("button", {
      name: "Speed 1.5×, change to 2×",
    });
    await expect(audio().playbackRate).toBe(1.5);
    await userEvent.click(speed);
    const save = args.client.savePosition as ReturnType<typeof fn>;
    await waitFor(
      () => expect(save.mock.lastCall?.[1]).toMatchObject({ rate: 2 }),
      { timeout: 4000 },
    );
  },
};

/**
 * Paused hours ago, then reloaded (a save since, on leaving): it resumes a little earlier,
 * by the time since the pause, but not before the paragraph's start.
 */
export const ResumeAfterAPause: Story = {
  args: {
    mode: "listen",
    client: client(
      book({
        index: 3,
        ms: start(3) + 8000,
        mode: "listen",
        updatedAt: Date.now(),
        pausedAt: Date.now() - 2 * 3_600_000,
      }),
    ),
  },
  play: async () => {
    // 15 s back would be in block 2: the paragraph's start (with its lead-in) instead.
    await waitFor(() => {
      expect(playhead()).toBeLessThan(start(3));
      expect(playhead()).toBeGreaterThan(start(3) - 3000);
    });
  },
};

/**
 * Paused and played again hours later in the same visit: the same rewind. The pause is
 * saved with the position, for a reload or another device, and cleared by playing.
 */
export const ResumeAfterAPauseHere: Story = {
  args: (() => {
    const savePosition = fn(async () => {});
    const b = book({ index: 3, ms: start(3) + 8000, mode: "listen" });
    return { mode: "listen" as const, client: { ...client(b), savePosition } };
  })(),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const saved = () =>
      (args.client.savePosition as ReturnType<typeof fn>).mock.lastCall?.[1];
    // Playing from where it was left, before the pause.
    await expectPlayhead(start(3) + 8000);
    await userEvent.click(canvas.getByRole("button", { name: "Pause" }));
    await waitFor(
      () => expect(saved()?.pausedAt).toBeGreaterThan(Date.now() - 10_000),
      { timeout: 4000 },
    );
    const now = Date.now;
    Date.now = () => now() + 2 * 3_600_000;
    try {
      await userEvent.click(canvas.getByRole("button", { name: "Play" }));
      await waitFor(() => {
        expect(playhead()).toBeLessThan(start(3));
        expect(playhead()).toBeGreaterThan(start(3) - 3000);
      });
    } finally {
      Date.now = now;
    }
    await waitFor(() => expect(saved()?.pausedAt).toBeNull(), {
      timeout: 4000,
    });
  },
};

/** An ebook alone has no speed to save: the one stored from listening stays. */
export const NoSpeedWithoutAudio: Story = {
  args: (() => {
    const savePosition = fn(async () => {});
    const b = book({ index: 2 });
    return {
      client: {
        ...client({ ...b, detail: { ...b.detail, audioMs: [] }, map: null }),
        savePosition,
      },
    };
  })(),
  play: async ({ args, canvasElement }) => {
    await within(canvasElement).findByRole("article", { name: "Book text" });
    const save = args.client.savePosition as ReturnType<typeof fn>;
    await waitFor(() => expect(save).toHaveBeenCalled(), { timeout: 4000 });
    await expect(save.mock.calls[0]?.[1].rate).toBeUndefined();
  },
};

/** Reading a book with no map (reprocessing) keeps the listening time it had. */
export const ReadingKeepsListeningTime: Story = {
  args: (() => {
    const savePosition = fn(async () => {});
    const b = { ...book({ index: 2, ms: 123_456, mode: "listen" }), map: null };
    return { client: { ...client(b), savePosition } };
  })(),
  play: async ({ args, canvasElement }) => {
    await within(canvasElement).findByRole("article", { name: "Book text" });
    const save = args.client.savePosition as ReturnType<typeof fn>;
    await waitFor(() => expect(save).toHaveBeenCalled(), { timeout: 4000 });
    await expect(save.mock.calls[0]?.[1]).toMatchObject({
      ms: 123_456,
      mode: "read",
    });
  },
};

// The book ends with short paragraphs, so its last page holds several.
const endings: ContentBlock[] = Array.from({ length: 8 }, (_, k) => ({
  id: `end-${k}`,
  spine: mockBook.content.at(-1)?.spine ?? 0,
  kind: "paragraph",
  text: "And the river ran on.",
}));

/** On the book's last page, the saved position is its last block, so the book counts as finished. */
export const LastPageFinishes: Story = {
  args: (() => {
    const savePosition = fn(async () => {});
    const b = { ...book({ index: 17 }), map: null };
    return {
      client: {
        ...client({ ...b, content: [...b.content, ...endings] }),
        savePosition,
      },
    };
  })(),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    let n = await laidOut(canvasElement);
    for (;;) {
      await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
      const next = pageNumber(canvasElement);
      if (next === n) break;
      n = next;
    }
    const save = args.client.savePosition as ReturnType<typeof fn>;
    await waitFor(
      () => expect(save.mock.lastCall?.[1]).toMatchObject({ blockId: "end-7" }),
      { timeout: 5000 },
    );
  },
};

/** No block map yet: Listen explains instead of switching. */
export const NotSynced: Story = {
  args: { client: client({ ...book({ index: 2 }), map: null }) },
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Listen from here · not synced" }),
    );
    await expect(canvas.getByRole("status")).toHaveTextContent(
      "Processing hasn't matched the audio to the text yet.",
    );
  },
};

/** Chapter I not synced yet: sync starts at chapter II. */
const lateSync = (b: MockBook): MockBook => ({
  ...b,
  map: b.map && {
    ...b.map,
    blocks: b.map.blocks.map((m, i) =>
      i < 10 ? { ...m, state: "unresolved", startMs: null } : m,
    ),
  },
});

/**
 * A tap on the disabled-looking Listen says why in the notice row, above the controls;
 * it stays after they close, until the page turns.
 */
export const ListenExplains: Story = {
  args: { client: client(lateSync(book({ index: 2 }))) },
  play: async ({ canvasElement }) => {
    const canvas = await showControls(canvasElement);
    const pill = canvas.getByRole("button", {
      name: "Listen from here · not synced here",
    });
    await expect(pill).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(pill);
    const why = canvas.getByRole("status");
    await expect(why).toHaveTextContent(
      "Audio sync starts at II. The Open Road.",
    );
    await expect(why.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      canvas.getByRole("slider", { name: "Page" }).getBoundingClientRect().top,
    );
    await userEvent.keyboard("{Escape}");
    await expect(canvas.getByRole("status")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    await waitFor(() => expect(canvas.queryByRole("status")).toBeNull());
    // Turning back doesn't bring it back.
    await userEvent.click(
      canvas.getByRole("button", { name: "Previous page" }),
    );
    await laidOut(canvasElement);
    await expect(canvas.queryByRole("status")).toBeNull();
  },
};

export const Loading: Story = {
  args: {
    client: { ...mockClient(), getContent: () => new Promise(() => {}) },
  },
};

/** The server's own failure: the plain words, the error behind Details, Try again opens
 * the book, and Library goes back. */
export const LoadFailed: Story = {
  args: {
    client: failsOnce(
      () => Promise.reject(new Error("the server answered 500")),
      "getBook",
      meta.args.client,
    ),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "The server ran into a problem",
    );
    await userEvent.click(canvas.getByText("Details"));
    await expect(canvas.getByText(/the server answered 500/)).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Library" }));
    await expect(args.onBack).toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(
      await canvas.findByRole("article", { name: "Book text" }),
    ).toBeInTheDocument();
  },
};
