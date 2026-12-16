import { expect, test } from "bun:test";
import { parse, render } from "./config-reference";

const env = `# Copy to .env.

# The folders. Required.
LIBRARY_DIRS=/path/to/books
# Seconds between scans (default: 300).
SCAN_INTERVAL_SECS=300

# The first admin; \`reset-password <username>\` resets it.
# ADMIN_USERNAME=admin
# ADMIN_PASSWORD=secret
# Or from a file; not both.
# ADMIN_PASSWORD_FILE=/run/secrets/x
# A proxy's <network> subnet.
# TRUSTED_PROXIES=172.20.0.0/16
`;

test("each variable keeps its own comment, set or commented out", () => {
  const { intro, entries } = parse(env);
  expect(intro).toEqual(["Copy to .env."]);
  expect(entries.map((e) => [e.vars, e.text])).toEqual([
    [["LIBRARY_DIRS"], ["The folders. Required."]],
    [["SCAN_INTERVAL_SECS"], ["Seconds between scans (default: 300)."]],
    [
      ["ADMIN_USERNAME", "ADMIN_PASSWORD"],
      ["The first admin; `reset-password <username>` resets it."],
    ],
    [["ADMIN_PASSWORD_FILE"], ["Or from a file; not both."]],
    [["TRUSTED_PROXIES"], ["A proxy's <network> subnet."]],
  ]);
});

test("angle brackets are escaped in prose, not in code", () => {
  const page = render(env);
  expect(page).toContain("`reset-password <username>` resets it.");
  expect(page).toContain("A proxy's &lt;network> subnet.");
  expect(page).toContain("## `ADMIN_USERNAME`, `ADMIN_PASSWORD`");
  expect(page).toContain(
    "```sh\nADMIN_USERNAME=admin\nADMIN_PASSWORD=secret\n```",
  );
});
