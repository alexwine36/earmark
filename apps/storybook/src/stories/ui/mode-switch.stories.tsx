import { ModeSwitch } from "@repo/ui/components/mode-switch";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "UI/ModeSwitch",
  component: ModeSwitch,
  args: { to: "listen", onSwitch: fn() },
} satisfies Meta<typeof ModeSwitch>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Listen: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(within(canvasElement).getByRole("button"));
    await expect(args.onSwitch).toHaveBeenCalledOnce();
  },
};

export const Read: Story = { args: { to: "read" } };

export const Unavailable: Story = {
  args: {
    unavailable: {
      label: "processing",
      reason:
        "Audio is synced up to chapter 11. This chapter is still being processed.",
    },
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Listen · processing" }),
    );
    await expect(args.onSwitch).not.toHaveBeenCalled();
    await expect(canvas.getByRole("status")).toHaveTextContent(
      "Audio is synced up to chapter 11",
    );
  },
};
