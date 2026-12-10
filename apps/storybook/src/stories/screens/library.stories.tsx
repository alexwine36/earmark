import { LibraryScreen } from "@repo/screens/library";
import { mockClient } from "@repo/screens/mock-client";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";

const meta = {
  title: "Screens/Library",
  component: LibraryScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient() },
} satisfies Meta<typeof LibraryScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Typical: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Readable · sync 41%"),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText("Waiting for the audiobook"),
    ).toBeInTheDocument();
    await expect(canvas.getByText("Wanted")).toBeInTheDocument();
  },
};

export const EmptyFirstRun: Story = { args: { client: mockClient([]) } };

export const LoadFailed: Story = {
  args: {
    client: { listBooks: () => Promise.reject(new Error("server offline")) },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "server offline",
    );
  },
};
