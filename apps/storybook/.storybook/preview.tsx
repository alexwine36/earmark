import "../src/styles.css";
import type { Preview } from "@storybook/react-vite";

const preview: Preview = {
  globalTypes: {
    theme: {
      description: "App theme",
      toolbar: {
        icon: "contrast",
        items: ["light", "dark"],
        dynamicTitle: true,
      },
    },
    page: {
      description: "Reader page theme",
      toolbar: {
        icon: "book",
        items: ["day", "sepia", "dusk", "night"],
        dynamicTitle: true,
      },
    },
  },
  initialGlobals: { theme: "light", page: "day" },
  decorators: [
    (Story, { globals }) => {
      document.documentElement.classList.toggle(
        "dark",
        globals.theme === "dark",
      );
      return (
        <div data-page={globals.page}>
          <Story />
        </div>
      );
    },
  ],
};

export default preview;
