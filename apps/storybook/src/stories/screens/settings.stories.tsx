import { APPEARANCE_KEY, watchTheme } from "@repo/screens/appearance";
import { mockClient } from "@repo/screens/mock-client";
import { SettingsScreen } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "Screens/Settings",
  component: SettingsScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onBack: fn(), onSignedOut: fn() },
  // What the page head's script does in the web app.
  beforeEach: () => {
    localStorage.removeItem(APPEARANCE_KEY);
    const stop = watchTheme(APPEARANCE_KEY);
    return () => {
      stop();
      localStorage.removeItem(APPEARANCE_KEY);
    };
  },
} satisfies Meta<typeof SettingsScreen>;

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

/** The server's version, from its health. */
export const Version: Story = {
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByText("Earmark 0.1.0"),
    ).toBeInTheDocument();
  },
};

/** Who is signed in; Sign out ends the session and forgets this device's settings. */
export const Account: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText("ada")).toBeInTheDocument();
    localStorage.setItem(APPEARANCE_KEY, '{"theme":"dark"}');
    await userEvent.click(canvas.getByRole("button", { name: "Sign out" }));
    await expect(args.onSignedOut).toHaveBeenCalled();
    await expect(localStorage.getItem(APPEARANCE_KEY)).toBeNull();
  },
};

/** With AUTH_DISABLED, Settings says so. */
export const SignInOff: Story = {
  args: {
    client: {
      ...mockClient(),
      auth: async () => ({
        user: { id: "1", role: "admin", oidcLinked: false, preferences: {} },
        setup: false,
        disabled: true,
      }),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/Sign-in is off/)).toBeInTheDocument();
    await expect(canvas.queryByRole("button", { name: "Sign out" })).toBeNull();
  },
};
