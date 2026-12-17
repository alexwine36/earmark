import {
  mockClient,
  mockReader,
  mockSignedIn,
} from "@repo/screens/mock-client";
import { SettingsScreen } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";
import { wide } from "./wide";

const meta = {
  title: "Screens/Settings/List",
  component: SettingsScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onBack: fn(), onOpen: fn() },
} satisfies Meta<typeof SettingsScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

const pages = (canvasElement: HTMLElement) =>
  within(within(canvasElement).getByRole("navigation", { name: "Settings" }))
    .getAllByRole("button")
    .map((b) => b.textContent);

/** An admin's list: Appearance, Account and Server, each opening its page. */
export const Admin: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Server" }),
    );
    await expect(args.onOpen).toHaveBeenCalledWith("server");
    await expect(pages(canvasElement)).toEqual([
      "Appearance",
      "Account",
      "Server",
    ]);
    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await expect(args.onBack).toHaveBeenCalled();
  },
};

/** A reader never sees Server. */
export const Reader: Story = {
  args: { client: mockSignedIn({ user: mockReader }) },
  play: async ({ canvasElement }) => {
    await within(canvasElement).findByText("Earmark 0.1.0");
    await expect(pages(canvasElement)).toEqual(["Appearance", "Account"]);
  },
};

/** Wide, for a reader: the sidebar has no Server, nor its Library. */
export const WideReader: Story = {
  args: { client: mockSignedIn({ user: mockReader }) },
  decorators: [wide("/settings")],
  play: async ({ canvasElement }) => {
    const sidebar = within(
      within(canvasElement).getByRole("navigation", { name: "Sidebar" }),
    );
    await sidebar.findByText("Earmark 0.1.0");
    await expect(
      sidebar.getAllByRole("link").map((a) => a.textContent),
    ).toEqual([
      "Library",
      "Reading",
      "Finished",
      "Ebook",
      "Audiobook",
      "Needs review",
      "Appearance",
      "Account",
    ]);
  },
};

/** With AUTH_DISABLED everyone is an admin: Server is there, for the library. */
export const SignInOff: Story = {
  args: {
    client: mockSignedIn({
      user: { ...mockReader, username: null, role: "admin" },
      disabled: true,
    }),
  },
  play: async ({ canvasElement }) => {
    await within(canvasElement).findByText("Earmark 0.1.0");
    await expect(pages(canvasElement)).toEqual([
      "Appearance",
      "Account",
      "Server",
    ]);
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
