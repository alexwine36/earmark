import { APPEARANCE_KEY } from "@repo/screens/appearance";
import {
  mockClient,
  mockDevices,
  mockReader,
  mockSignedIn,
} from "@repo/screens/mock-client";
import { AccountSettings } from "@repo/screens/settings";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

const meta = {
  title: "Screens/Settings/Account",
  component: AccountSettings,
  parameters: { layout: "fullscreen" },
  args: {
    client: mockClient(),
    onBack: fn(),
    onSignedOut: fn(),
    onConnect: fn(),
  },
} satisfies Meta<typeof AccountSettings>;

export default meta;
type Story = StoryObj<typeof meta>;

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

/** With AUTH_DISABLED, the page says so, and there are no keys. */
export const SignInOff: Story = {
  args: {
    client: mockSignedIn({
      user: { ...mockReader, username: null, role: "admin" },
      disabled: true,
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/Sign-in is off/)).toBeInTheDocument();
    await expect(canvas.queryByRole("button", { name: "Sign out" })).toBeNull();
    await expect(
      canvas.queryByRole("heading", { name: "API keys" }),
    ).toBeNull();
  },
};

/**
 * A reader has their own keys. A new key is shown once; it is then listed by its first
 * characters, and revoked.
 */
export const ApiKeys: Story = {
  args: { client: mockSignedIn({ user: mockReader }) },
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
 * The devices the app is signed in on, with when and where from each was last used;
 * Revoke signs one out.
 */
export const Devices: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const revoke = await canvas.findByRole("button", {
      name: "Revoke Ada's iPhone",
    });
    await expect(canvas.getByText(/from 203\.0\.113\.9/)).toBeInTheDocument();
    await userEvent.click(revoke);
    await waitFor(() => expect(canvas.queryByText("Ada's iPhone")).toBeNull());
    await expect(canvas.getByText("iPad")).toBeInTheDocument();
  },
};

/**
 * Connect a phone: the QR code stays hidden until Show code, then shows with how long it
 * works and the server it names; New code replaces it.
 */
export const ConnectPhone: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const qr = { name: "QR code to connect a phone" };
    const show = await canvas.findByRole("button", { name: "Show code" });
    await expect(canvas.queryByRole("img", qr)).toBeNull();
    await userEvent.click(show);
    await expect(await canvas.findByRole("img", qr)).toBeInTheDocument();
    await expect(canvas.getByRole("timer")).toHaveTextContent(/Works for 3:00/);
    await expect(
      canvas.getByText("Server: https://earmark.example.com"),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "New code" }));
    await expect(canvas.getByRole("img", qr)).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Done" }));
    await expect(canvas.queryByRole("img", qr)).toBeNull();
  },
};

/** Without PUBLIC_URL the code names the page's own server; it is put away when it expires. */
export const ConnectPhoneExpired: Story = {
  args: {
    client: {
      ...mockClient(),
      pairingCode: async () => ({ code: "x", server: null, expiresIn: 1 }),
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Show code" }),
    );
    await expect(
      canvas.getByText(`Server: ${location.origin}`),
    ).toBeInTheDocument();
    await expect(
      await canvas.findByText("The code expired.", {}, { timeout: 3000 }),
    ).toBeInTheDocument();
    await expect(
      canvas.queryByRole("img", { name: "QR code to connect a phone" }),
    ).toBeNull();
  },
};

/**
 * With a provider, an account without an identity offers to connect one; why connecting
 * failed comes back as `error`.
 */
export const Connect: Story = {
  args: {
    client: mockSignedIn({
      user: mockReader,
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

/**
 * In the app: the server it's connected to. Connecting a phone, API keys and the sign-in
 * provider need a browser's session, so each opens on the web instead.
 */
export const InTheApp: Story = {
  args: {
    client: {
      ...mockSignedIn({
        user: mockReader,
        oidc: { buttonText: "Sign in with Authentik", autoLaunch: false },
      }),
      // The phone asking is the first.
      devices: async () =>
        mockDevices().map((d, i) => ({ ...d, current: i === 0 })),
    },
    app: { server: "https://earmark.example.com", onWeb: fn() },
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByText("Connected to https://earmark.example.com"),
    ).toBeInTheDocument();
    // Only the phone asking is marked.
    const mark = await canvas.findByText("· This device");
    await expect(mark).toBeVisible();
    await expect(mark.parentElement).toHaveTextContent("Ada's iPhone");
    await expect(canvas.getAllByText("· This device")).toHaveLength(1);
    await expect(
      canvas.queryByRole("button", { name: "Show code" }),
    ).toBeNull();
    await expect(
      canvas.queryByRole("button", { name: "Create key" }),
    ).toBeNull();
    await expect(
      canvas.queryByRole("button", { name: /^Connect Sign in/ }),
    ).toBeNull();
    const keys = within(canvas.getByRole("region", { name: "API keys" }));
    await userEvent.click(
      keys.getByRole("button", { name: "Open on the web" }),
    );
    await expect(args.app?.onWeb).toHaveBeenCalledWith(
      "/settings/account#api-keys",
    );
  },
};
