import {
  MOCK_PASSWORD,
  MOCK_SETUP_CODE,
  mockClient,
} from "@repo/screens/mock-client";
import { SetupScreen, SignInScreen } from "@repo/screens/sign-in";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";

const meta = {
  title: "Screens/Sign in",
  component: SignInScreen,
  parameters: { layout: "fullscreen" },
  args: { client: mockClient(), onSignedIn: fn() },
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

/** The first run: the code from the server's log, then the admin's account. */
export const Setup: StoryObj<typeof SetupScreen> = {
  render: (args) => <SetupScreen {...args} />,
  args: { client: mockClient(), onDone: fn() },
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
