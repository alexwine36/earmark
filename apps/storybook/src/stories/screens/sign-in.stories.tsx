import {
  MOCK_PASSWORD,
  MOCK_SETUP_CODE,
  mockClient,
} from "@repo/screens/mock-client";
import {
  ConfirmConnect,
  ConnectScreen,
  SetupScreen,
  SignInScreen,
} from "@repo/screens/sign-in";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";

const meta = {
  title: "Screens/Sign in",
  component: SignInScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onSignedIn: fn(), onProvider: fn() },
} satisfies Meta<typeof SignInScreen>;

export default meta;
type Story = StoryObj<typeof meta>;

/** A wrong password shows the server's message; the right one signs in. */
export const SignIn: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.type(canvas.getByLabelText("Username"), "ada");
    await userEvent.type(canvas.getByLabelText("Password"), "wrong horse");
    await userEvent.click(canvas.getByRole("button", { name: "Sign in" }));
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "Wrong username or password.",
    );
    await expect(args.onSignedIn).not.toHaveBeenCalled();
    await userEvent.clear(canvas.getByLabelText("Password"));
    await userEvent.type(canvas.getByLabelText("Password"), MOCK_PASSWORD);
    await userEvent.click(canvas.getByRole("button", { name: "Sign in" }));
    await expect(args.onSignedIn).toHaveBeenCalled();
  },
};

/**
 * A sign-in the app started: the page first names the device and asks; then it says so, and
 * once signed in the browser goes back to the app (`onSignedIn` gets its URI), staying
 * signed out itself.
 */
export const ForTheApp: Story = {
  args: { mobile: "abc" },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", {
      name: "Sign in the Earmark app on Ada's iPhone?",
    });
    await expect(canvas.queryByLabelText("Password")).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: "Continue" }));
    await expect(
      await canvas.findByText(/This browser stays signed out/),
    ).toBeInTheDocument();
    await expect(
      canvas.getByText(/This browser stays signed out/),
    ).toBeInTheDocument();
    await userEvent.type(canvas.getByLabelText("Username"), "ada");
    await userEvent.type(canvas.getByLabelText("Password"), MOCK_PASSWORD);
    await userEvent.click(canvas.getByRole("button", { name: "Sign in" }));
    await expect(args.onSignedIn).toHaveBeenCalledWith(
      "earmark://auth?code=mock&state=mock",
    );
  },
};

/** With a sign-in provider: its button, and why the last try there failed. */
const withProvider = (autoLaunch: boolean) => ({
  ...mockClient(),
  auth: async () => ({
    user: null,
    setup: false,
    disabled: false,
    oidc: { buttonText: "Sign in with Authentik", autoLaunch },
  }),
});

/** The provider's words are quoted, and cut short: anyone can write them in a link. */
export const ProviderRefused: Story = {
  args: {
    client: withProvider(false),
    error: {
      code: "oidc_exchange",
      detail: `The code has expired.${" x".repeat(200)}`,
    },
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const alert = canvas.getByRole("alert");
    await expect(alert).toHaveTextContent(
      "The sign-in provider refused the sign-in: The code has expired.",
    );
    await expect(alert.textContent?.length).toBeLessThan(260);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Sign in with Authentik" }),
    );
    await expect(args.onProvider).toHaveBeenCalledOnce();
  },
};

/** Auto-launch goes straight to the provider, unless `?local` asks for the form. */
export const AutoLaunch: Story = {
  args: { client: withProvider(true) },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Sign in with Authentik" });
    await expect(args.onProvider).toHaveBeenCalled();
  },
};

/** Never for a sign-in the app started: the user says yes first, then picks the provider. */
export const AutoLaunchForTheApp: Story = {
  args: { client: withProvider(true), mobile: "abc" },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Continue" }),
    );
    await canvas.findByRole("button", { name: "Sign in with Authentik" });
    await expect(args.onProvider).not.toHaveBeenCalled();
  },
};

/** Cancel leaves the app's sign-in: nothing is sent. */
export const CancelForTheApp: Story = {
  args: { mobile: "abc" },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Cancel" }),
    );
    await expect(
      canvas.getByRole("heading", { name: "Not signed in" }),
    ).toBeInTheDocument();
    await expect(args.onSignedIn).not.toHaveBeenCalled();
  },
};

export const AutoLaunchLocal: Story = {
  args: { client: withProvider(true), local: true },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Sign in with Authentik" });
    await expect(args.onProvider).not.toHaveBeenCalled();
  },
};

/** The first run: the code from the server's log, then the admin's account. */
export const Setup: StoryObj<typeof SetupScreen> = {
  render: (args) => <SetupScreen {...args} />,
  args: { client: mockClient(), onDone: fn(), onProvider: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("At least 8 characters.")).toBeVisible();
    await userEvent.type(canvas.getByLabelText("Setup code"), "AAAA-AAAA");
    await userEvent.type(canvas.getByLabelText("Username"), "ada");
    await userEvent.type(canvas.getByLabelText("Password"), MOCK_PASSWORD);
    await userEvent.click(canvas.getByRole("button", { name: "Create admin" }));
    await expect(await canvas.findByRole("alert")).toHaveTextContent(
      "Check the server's log",
    );
    await userEvent.clear(canvas.getByLabelText("Setup code"));
    await userEvent.type(
      canvas.getByLabelText("Setup code"),
      MOCK_SETUP_CODE.toLowerCase(),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Create admin" }));
    await expect(args.onDone).toHaveBeenCalled();
  },
};

/** In setup with a provider: its admin group's members sign in there; a refusal shows. */
export const SetupWithProvider: StoryObj<typeof SetupScreen> = {
  render: (args) => <SetupScreen {...args} />,
  args: {
    client: withProvider(true),
    onDone: fn(),
    onProvider: fn(),
    error: { code: "oidc_no_account" },
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("alert")).toHaveTextContent(
      "No account here matches your sign-in.",
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Sign in with Authentik" }),
    );
    await expect(args.onProvider).toHaveBeenCalledOnce();
  },
};

/**
 * The mobile app's first run: Scan QR code, or the browser at an address, with a warning
 * for plain http past the home network. A failed pairing says why.
 */
export const Connect: StoryObj<typeof ConnectScreen> = {
  render: (args) => <ConnectScreen {...args} />,
  args: {
    onScan: fn(),
    onBrowser: fn(async () => {}),
    error:
      "That code didn't work: it was used, or it expired. Show a new one in Settings › Devices and scan again.",
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole("alert")).toHaveTextContent(
      /it was used, or it expired/,
    );
    await userEvent.click(canvas.getByRole("button", { name: "Scan QR code" }));
    await expect(args.onScan).toHaveBeenCalled();
    const address = canvas.getByLabelText("Server address");
    await userEvent.type(address, "http://earmark.example.com");
    await expect(canvas.getByText(/unencrypted/)).toBeInTheDocument();
    await userEvent.clear(address);
    await userEvent.type(address, "http://192.168.1.20:8080");
    await expect(canvas.queryByText(/unencrypted/)).toBeNull();
    await userEvent.click(
      canvas.getByRole("button", { name: "Sign in with the browser" }),
    );
    await expect(args.onBrowser).toHaveBeenCalledWith(
      "http://192.168.1.20:8080",
    );
    // Back from the browser without signing in: it can be tried again.
    await waitFor(() =>
      expect(
        canvas.getByRole("button", { name: "Sign in with the browser" }),
      ).toBeEnabled(),
    );
  },
};

/** A host in another script is shown as the DNS sees it, not as a look-alike. */
export const ConfirmConnectingPunycode: StoryObj<typeof ConfirmConnect> = {
  render: (args) => <ConfirmConnect {...args} />,
  args: {
    server: "https://xn--bcher-kva.example",
    username: "ada",
    onConnect: fn(async () => {}),
    onCancel: fn(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("xn--bcher-kva.example")).toBeInTheDocument();
    await expect(canvas.queryByText(/unencrypted/)).toBeNull();
  },
};

/** After a scan: the app asks before it keeps the tokens, naming the server and the user. */
export const ConfirmConnecting: StoryObj<typeof ConfirmConnect> = {
  render: (args) => <ConfirmConnect {...args} />,
  args: {
    server: "http://earmark.example.com",
    username: "ada",
    onConnect: fn(async () => {}),
    onCancel: fn(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("heading", { name: "Connect to this server?" }),
    ).toBeInTheDocument();
    await expect(canvas.getByText("earmark.example.com")).toBeInTheDocument();
    await expect(canvas.getByText("as ada")).toBeInTheDocument();
    await expect(canvas.getByText(/unencrypted/)).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Cancel" }));
    await expect(args.onCancel).toHaveBeenCalled();
    await userEvent.click(canvas.getByRole("button", { name: "Connect" }));
    await expect(args.onConnect).toHaveBeenCalled();
  },
};
