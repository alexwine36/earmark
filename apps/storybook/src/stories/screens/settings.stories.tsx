import { APPEARANCE_KEY, watchTheme } from "@repo/screens/appearance";
import type { AuthStatus } from "@repo/screens/client";
import { mockClient } from "@repo/screens/mock-client";
import { SettingsScreen } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "Screens/Settings",
  component: SettingsScreen,
  parameters: { layout: "fullscreen" },
  args: {
    client: mockClient(),
    onBack: fn(),
    onSignedOut: fn(),
    onConnect: fn(),
  },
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
    const account = within(
      await canvas.findByRole("region", { name: "Account" }),
    );
    await expect(await account.findByText("ada")).toBeInTheDocument();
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
        user: {
          id: "1",
          username: null,
          role: "admin",
          oidcLinked: false,
          preferences: {},
        },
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

/** A client whose `auth` answers `status`'s user and provider. */
const signedIn = (status: Partial<AuthStatus> & Pick<AuthStatus, "user">) => ({
  ...mockClient(),
  auth: async () => ({ setup: false, disabled: false, ...status }),
});

/** A new key is shown once; it is then listed by its first characters, and revoked. */
export const ApiKeys: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.type(await canvas.findByLabelText("Name"), "downloader");
    await userEvent.click(canvas.getByRole("radio", { name: "90 days" }));
    await userEvent.click(canvas.getByRole("button", { name: "Create key" }));
    const shown = await canvas.findByRole("status");
    await expect(shown).toHaveTextContent(/won't be shown again/);
    await expect(shown).toHaveTextContent(/ek_mock5K2p/);
    await expect(
      await canvas.findByText(/Last used.*Expires/),
    ).toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: "Revoke downloader" }),
    );
    await expect(
      canvas.queryByRole("button", { name: "Revoke downloader" }),
    ).toBeNull();
  },
};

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

/** The audit log, for admins: a failed sign-in with why. */
export const Activity: Story = {
  play: async ({ canvasElement }) => {
    await expect(
      await within(canvasElement).findByText(
        /failed to sign in: bad_credentials/,
      ),
    ).toBeInTheDocument();
  },
};

/** A reader has their own keys, and no users or activity. */
export const Reader: Story = {
  args: {
    client: signedIn({
      user: {
        id: "2",
        username: "bob",
        role: "user",
        oidcLinked: false,
        preferences: {},
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("heading", { name: "API keys" }),
    ).toBeInTheDocument();
    await expect(canvas.queryByRole("heading", { name: "Users" })).toBeNull();
    await expect(
      canvas.queryByRole("heading", { name: "Activity" }),
    ).toBeNull();
  },
};

/**
 * With a provider, an account without an identity offers to connect one; why connecting
 * failed comes back as `error`.
 */
export const Connect: Story = {
  args: {
    client: signedIn({
      user: {
        id: "2",
        username: "bob",
        role: "user",
        oidcLinked: false,
        preferences: {},
      },
      oidc: { buttonText: "Sign in with Authentik", autoLaunch: false },
    }),
    error: { code: "oidc_already_linked" },
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "That sign-in is already connected to another account.",
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Connect Sign in with Authentik" }),
    );
    await expect(args.onConnect).toHaveBeenCalled();
  },
};
