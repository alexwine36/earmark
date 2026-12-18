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
  args: {
    client: mockClient(),
    onBack: fn(),
    onLibrary: fn(),
    onJobs: fn(),
  },
} satisfies Meta<typeof ServerSettings>;

export default meta;
type Story = StoryObj<typeof meta>;

/**
 * An admin sees every user and the URIs to register; the last admin can't be made a reader,
 * a new user is added, and deleting asks once more.
 */
export const Users: Story = {
  play: async ({ canvasElement }) => {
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
  },
};

/** An admin signs out every device the app is signed in on for a user, after a second click. */
export const SignOutDevices: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Sign out 2 devices" }),
    );
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Sign ada out of the app on all 2 devices",
      }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByRole("button", { name: /Sign out \d devices?/ }),
      ).toBeNull(),
    );
  },
};

/** Library and Jobs open their own pages. */
export const Library: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Library" }),
    );
    await expect(args.onLibrary).toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("button", { name: "Jobs" }));
    await expect(args.onJobs).toHaveBeenCalled();
  },
};

/** With AUTH_DISABLED there are no users or sign-ins: only Library. */
export const SignInOff: Story = {
  args: {
    client: mockSignedIn({
      user: { ...mockReader, username: null, role: "admin" },
      disabled: true,
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Library" });
    await expect(canvas.queryByRole("heading", { name: "Users" })).toBeNull();
    await expect(
      canvas.queryByRole("heading", { name: "Activity" }),
    ).toBeNull();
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

/** In the app, users are managed there, and the audit log opens on the web. */
export const InTheApp: Story = {
  args: { app: { server: "https://earmark.example.com", onWeb: fn() } },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("button", { name: "Make reader" }),
    ).toBeInTheDocument();
    await expect(canvas.queryByText(/failed to sign in/)).toBeNull();
    await userEvent.click(
      canvas.getByRole("button", { name: "Open on the web" }),
    );
    await expect(args.app?.onWeb).toHaveBeenCalledWith(
      "/settings/server#activity",
    );
  },
};
