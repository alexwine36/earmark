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

/** Looks disabled, but still takes a tap (aria-disabled), so the screen can say why. */
export const Unavailable: Story = {
  args: { unavailable: "processing" },
  play: async ({ args, canvasElement }) => {
    const pill = within(canvasElement).getByRole("button", {
      name: "Listen · processing",
    });
    await expect(pill).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(pill);
    await expect(args.onSwitch).toHaveBeenCalledOnce();
  },
};
