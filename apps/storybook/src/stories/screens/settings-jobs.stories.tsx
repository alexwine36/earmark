import type { Jobs } from "@repo/screens/client";
import { mockClient, mockJobs } from "@repo/screens/mock-client";
import { JobsSettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";
import { failsOnce } from "./failing";

/** The mock client, the server's jobs being `jobs`. */
const client = (jobs: Jobs) => ({ ...mockClient(), jobs: async () => jobs });

const meta = {
  title: "Screens/Settings/Jobs",
  component: JobsSettings,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onBack: fn(), onBook: fn() },
} satisfies Meta<typeof JobsSettings>;

export default meta;
type Story = StoryObj<typeof meta>;

const section = (canvasElement: HTMLElement, name: string) =>
  within(within(canvasElement).getByRole("region", { name }));

/**
 * Busy: a book's round runs, with its chunks; the rest wait in the order the server takes
 * them; each book opens its page.
 */
export const Busy: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Middlemarch");
    const running = section(canvasElement, "Running now");
    await expect(
      running.getByText(/^Round 2 · 27 of 40 chunks · started/),
    ).toBeInTheDocument();
    const waiting = section(canvasElement, "Waiting");
    await expect(
      waiting.getAllByRole("button").map((b) => b.textContent),
    ).toEqual(["Emma", "Persuasion", "The Wind in the Willows"]);
    await expect(
      waiting.getByText(/^Improving sync · 40% of the audio checked · started/),
    ).toBeInTheDocument();
    await expect(
      section(canvasElement, "Recent").getByText("First pass · Ready"),
    ).toBeInTheDocument();
    await expect(canvas.getByText(/took 15 min$/)).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Persuasion" }));
    await expect(args.onBook).toHaveBeenCalledWith("persuasion");
  },
};

/** Nothing to do: each section says so. */
export const Idle: Story = {
  args: { client: client({ ...mockJobs, running: [], waiting: [] }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("The server isn't processing anything."),
    ).toBeInTheDocument();
    await expect(canvas.getByText("Nothing is waiting.")).toBeInTheDocument();
  },
};

/** The server is busy, so the dense pass waits, and says why. */
export const DensePaused: Story = {
  args: {
    client: client({
      ...mockJobs,
      running: [],
      dense: { state: "paused", load: 0.82, limit: 0.5 },
    }),
  },
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByText(
        "Improving synced books waits while the server is busy: load 0.82 of the limit 0.50.",
      ),
    ).toBeInTheDocument();
  },
};

/** A run that failed shows its error; a dense round that would have been worse keeps the sync. */
export const Failure: Story = {
  args: {
    client: client({
      ...mockJobs,
      recent: [
        {
          id: "dracula",
          title: "Dracula",
          kind: "firstPass",
          outcome: "failed",
          error:
            "none of the ebook's text was found in the audio, so they may not be the same book",
          startedAt: 1_765_799_000,
          finishedAt: 1_765_799_030,
        },
        {
          id: "willows",
          title: "The Wind in the Willows",
          kind: "dense",
          outcome: "kept",
          error:
            "the dense pass's map was worse (40 anchors, 81% synced, against 42, 83%), so the sync it had stays and the pass ends",
          startedAt: null,
          finishedAt: 1_765_798_000,
        },
        {
          id: null,
          title: "Ivanhoe",
          kind: "firstPass",
          outcome: "ready",
          error: null,
          startedAt: null,
          finishedAt: 1_765_797_000,
        },
        ...mockJobs.recent,
      ],
    }),
  },
  play: async ({ canvasElement }) => {
    await within(canvasElement).findByText("Dracula");
    const recent = section(canvasElement, "Recent");
    await expect(recent.getByText("First pass · Failed")).toBeInTheDocument();
    await expect(
      recent.getByText(/^none of the ebook's text was found/),
    ).toBeInTheDocument();
    await expect(
      recent.getByText("Improving sync · Kept the sync it had"),
    ).toBeInTheDocument();
    // A book gone from the library since shows its title, without a link.
    await expect(recent.getByText("Ivanhoe").tagName).toBe("SPAN");
  },
};

/** Many books wait (after a sync update): the first are listed, the rest counted. */
export const ManyWaiting: Story = {
  args: { client: client({ ...mockJobs, waitingTotal: 120 }) },
  play: async ({ canvasElement }) => {
    const waiting = section(canvasElement, "Waiting");
    await expect(await waiting.findByText("And 117 more.")).toBeInTheDocument();
  },
};

/** A refresh fails after the jobs loaded: they stay, saying when they're from. */
export const Stale: Story = {
  args: {
    client: {
      ...mockClient(),
      jobs: (() => {
        let calls = 0;
        return () =>
          calls++
            ? Promise.reject(new Error("database is locked"))
            : Promise.resolve(mockJobs);
      })(),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Middlemarch");
    await expect(
      await canvas.findByRole("status", {}, { timeout: 7000 }),
    ).toHaveTextContent(/^Couldn't refresh. Showing the jobs as of /);
    await expect(canvas.getByText("Middlemarch")).toBeInTheDocument();
  },
};

/** The jobs don't load: it says why and tries again on its own, after 2 s. */
export const LoadFailed: Story = {
  args: {
    client: failsOnce(
      () => Promise.reject(new Error("database is locked")),
      "jobs",
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "The server ran into a problem",
    );
    await expect(
      await canvas.findByText("Middlemarch", {}, { timeout: 4000 }),
    ).toBeInTheDocument();
  },
};
