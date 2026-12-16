import { APPEARANCE_KEY, watchTheme } from "@repo/screens/appearance";
import { AppearanceSettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "Screens/Settings/Appearance",
  component: AppearanceSettings,
  parameters: { layout: "fullscreen" },
  args: { onBack: fn() },
  // What the page head's script does in the web app.
  beforeEach: () => {
    localStorage.removeItem(APPEARANCE_KEY);
    const stop = watchTheme(APPEARANCE_KEY);
    return () => {
      stop();
      localStorage.removeItem(APPEARANCE_KEY);
    };
  },
} satisfies Meta<typeof AppearanceSettings>;

export default meta;
type Story = StoryObj<typeof meta>;

const stored = () => JSON.parse(localStorage.getItem(APPEARANCE_KEY) ?? "{}");
const dark = () => document.documentElement.classList.contains("dark");

/** The theme applies at once, and every choice is kept. */
export const Appearance: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("radio", { name: "System" })).toBeChecked();
    await userEvent.click(canvas.getByRole("radio", { name: "Dark" }));
    await expect(dark()).toBe(true);
    await userEvent.click(canvas.getByRole("radio", { name: "Light" }));
    await expect(dark()).toBe(false);
    await userEvent.click(
      canvas.getByRole("switch", { name: /Tint from cover/ }),
    );
    await userEvent.click(canvas.getByRole("radio", { name: "List" }));
    await expect(stored()).toEqual({
      theme: "light",
      tint: false,
      librarySize: "list",
    });
  },
};
