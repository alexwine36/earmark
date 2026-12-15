import { expect, test } from "bun:test";
import { signInError } from "./sign-in";

test("the provider's words are quoted only where the message says so, cut short", () => {
  const long = "x".repeat(500);
  expect(signInError("oidc_provider_error", "Not for you.")).toBe(
    "The sign-in provider said: Not for you.",
  );
  expect(signInError("oidc_exchange", long)).toBe(
    `The sign-in provider refused the sign-in: ${"x".repeat(200)}`,
  );
  // A link can't make another message say something else.
  expect(signInError("oidc_state", "Call 555-0100")).not.toContain("555");
  expect(signInError("made_up", "Call 555-0100")).toBe(
    "Signing in didn't work. Try again.",
  );
});
