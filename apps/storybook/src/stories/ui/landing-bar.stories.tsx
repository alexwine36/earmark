import { LandingBar } from "@repo/ui/components/landing-bar";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "UI/LandingBar",
  component: LandingBar,
  args: {
    tone: "guessed",
    onDismiss: fn(),
    onEarlier: fn(),
    onLater: fn(),
    children: (
      <>
        <b>Close match.</b> Started a few seconds early.
      </>
    ),
  },
} satisfies Meta<typeof LandingBar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Close: Story = {
  play: async ({ args, canvasElement }) => {
    await userEvent.click(
      within(canvasElement).getByRole("button", { name: "Later ›" }),
    );
    await expect(args.onLater).toHaveBeenCalledOnce();
  },
};

export const Unsynced: Story = {
  args: {
    tone: "unresolved",
    onEarlier: undefined,
    children: (
      <>
        <b>This part isn't synced yet.</b> Started at the last sure point.
      </>
    ),
  },
};
