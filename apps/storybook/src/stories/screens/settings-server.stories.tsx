import {
  mockClient,
  mockReader,
  mockSignedIn,
} from "@repo/screens/mock-client";
import { ServerSettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

const meta = {
  title: "Screens/Settings/Server",
  component: ServerSettings,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onBack: fn(), onRefused: fn() },
} satisfies Meta<typeof ServerSettings>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * An admin sees every user and the URIs to register; the last admin can't be made a reader,
 * a new user is added, and deleting asks once more.
 */
export const Users: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText(
        "https://earmark.example.com/api/auth/oidc/callback",
      ),
    ).toBeInTheDocument();
    // Only ada is an admin.
    await userEvent.click(
      await canvas.findByRole("button", { name: "Make reader" }),
    );
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      /last admin/,
    );
    const form = within(canvas.getByRole("form", { name: "Add a user" }));
    await userEvent.type(form.getByLabelText("Username"), "cy");
    await userEvent.click(form.getByRole("button", { name: "Add user" }));
    await expect(await canvas.findByText("cy")).toBeInTheDocument();
    const cy = canvas.getByText("cy").closest("li") as HTMLElement;
    await userEvent.click(within(cy).getByRole("button", { name: "Delete" }));
    await userEvent.click(
      canvas.getByRole("button", { name: /Delete cy and their/ }),
    );
    await expect(canvas.queryByText("cy")).toBeNull();
    await expect(args.onRefused).not.toHaveBeenCalled();
  },
};

/** The audit log: a failed sign-in with why. */
export const Activity: Story = {
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByText(
        /failed to sign in: bad_credentials/,
      ),
    ).toBeInTheDocument();
  },
};

/** A reader who opens the page is sent back to the list, and sees nothing of it. */
export const Reader: Story = {
  args: { client: mockSignedIn({ user: mockReader }) },
  play: async ({ args, canvasElement }) => {
    await waitFor(() => expect(args.onRefused).toHaveBeenCalled());
    const canvas = within(canvasElement);
    await expect(canvas.queryByRole("heading", { name: "Users" })).toBeNull();
    await expect(
      canvas.queryByRole("heading", { name: "Activity" }),
    ).toBeNull();
  },
};
