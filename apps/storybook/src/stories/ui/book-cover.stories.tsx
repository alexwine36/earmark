import { tintStyle } from "@repo/screens/appearance";
import { BookCover } from "@repo/ui/components/book-cover";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";

const meta = {
  title: "UI/BookCover",
  component: BookCover,
  args: {
    title: "The Wind in the Willows",
    author: "Kenneth Grahame",
    className: "w-40",
  },
} satisfies Meta<typeof BookCover>;

export default meta;
type Story = StoryObj<typeof meta>;

/** No cover in the files: the generated one, coloured from the title. */
export const Generated: Story = {};

export const Started: Story = { args: { progress: 38 } };

/** Opened, not started: an empty bar. */
export const NotStarted: Story = { args: { progress: 0 } };

export const Large: Story = { args: { progress: 38, large: true } };

/** Square audiobook art, centred on its own tint. */
export const Square: Story = {
  args: {
    src: "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1 1'%3E%3Crect width='1' height='1' fill='%23305080'/%3E%3C/svg%3E",
    style: tintStyle({ hue: 250, chroma: 0.1 }, true),
  },
};

export const Small: Story = { args: { progress: 60, className: "w-12" } };

/** The image fails to load: the generated cover stands in. */
export const Broken: Story = {
  args: { src: "/no-such-cover.jpg" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("The Wind in the Willows"),
    ).toBeInTheDocument();
    await expect(canvasElement.querySelector("img")).toBeNull();
  },
};
