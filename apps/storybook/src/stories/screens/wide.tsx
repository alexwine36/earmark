import type { DataClient } from "@repo/screens/client";
import { mockClient } from "@repo/screens/mock-client";
import { Sidebar } from "@repo/screens/sidebar";
import type { Decorator } from "@storybook/react-vite";

/**
 * The story in the wide screens' sidebar layout at `current`, `width` wide: by default the
 * window's, but at least 1280 px, so the sidebar shows (from 1024) in a narrow test browser.
 */
export const wide =
  (current: string, width = "max(100%, 1280px)"): Decorator =>
  (Story, { args }) => (
    <div style={{ width }}>
      <Sidebar
        // The story's client, or an admin's for a page without one (Appearance).
        client={(args as { client?: DataClient }).client ?? mockClient()}
        current={current}
        onGo={() => {}}
      >
        <Story />
      </Sidebar>
    </div>
  );
