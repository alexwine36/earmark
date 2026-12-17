import { APPEARANCE_KEY, watchTheme } from "@repo/screens/appearance";
import { AppearanceSettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";
import { wide } from "./wide";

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

/** Wide: beside the sidebar, Appearance marked as the page; no Back, the sidebar is the way. */
export const Wide: Story = {
  decorators: [wide("/settings/appearance")],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const sidebar = within(canvas.getByRole("navigation", { name: "Sidebar" }));
    await expect(
      sidebar.getByRole("link", { name: "Appearance" }),
    ).toHaveAttribute("aria-current", "page");
    // An admin's: Server, with its Library under it, after the library's own.
    await expect(
      await sidebar.findByRole("link", { name: "Server" }),
    ).toHaveAttribute("href", "/settings/server");
    await expect(
      sidebar
        .getAllByRole("link", { name: "Library" })
        .map((a) => a.getAttribute("href")),
    ).toEqual(["/", "/settings/server/library"]);
    await expect(await sidebar.findByText("Earmark 0.1.0")).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Back" })).toBeNull();
  },
};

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
