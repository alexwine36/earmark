import { type Tint, tintStyle } from "@repo/screens/appearance";
import { Button } from "@repo/ui/components/button";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";

const meta = {
  title: "UI/Theme",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const SWATCHES = [
  ["bg-background text-foreground", "Background"],
  ["bg-card text-card-foreground", "Card"],
  ["bg-muted text-muted-foreground", "Muted"],
  ["bg-primary text-primary-foreground", "Primary"],
  ["bg-warning text-warning-foreground", "Warning"],
  ["bg-destructive text-white", "Destructive"],
];

const TINTS: [string, Tint | null][] = [
  ["No cover (neutral)", null],
  ["Grey cover (neutral)", { hue: 60, chroma: 0.01 }],
  ["Red", { hue: 25, chroma: 0.15 }],
  ["Amber", { hue: 70, chroma: 0.12 }],
  ["Green", { hue: 145, chroma: 0.1 }],
  ["Blue", { hue: 240, chroma: 0.12 }],
  ["Violet", { hue: 300, chroma: 0.1 }],
];

function Tokens() {
  return (
    <div className="min-h-screen space-y-6 bg-background p-6 text-foreground">
      <div className="grid grid-cols-3 gap-2">
        {SWATCHES.map(([cls, name]) => (
          <div key={name} className={`rounded-md border p-3 text-sm ${cls}`}>
            {name}
          </div>
        ))}
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        {TINTS.map(([name, tint]) => (
          <section
            key={name}
            aria-label={name}
            className="tint rounded-xl bg-tint p-4 text-tint-foreground"
            style={tintStyle(tint, true)}
          >
            <div className="font-reading text-lg">The Wind in the Willows</div>
            <div className="text-sm text-tint-muted-foreground">
              {name} · Chapter 3 of 12
            </div>
            <div className="mt-3 grid grid-cols-2 gap-2">
              <Button
                variant="outline"
                className="border-tint-foreground/30 bg-transparent text-tint-foreground"
              >
                Read
              </Button>
              <Button className="bg-tint-button text-tint-button-foreground hover:bg-tint-button/90">
                Listen
              </Button>
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}

const background = (el: HTMLElement) => getComputedStyle(el).backgroundColor;

/** The tint formulas resolve: a hue gives a colour, and each hue a different one. */
export const Light: Story = {
  globals: { theme: "light" },
  render: Tokens,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const red = background(canvas.getByRole("region", { name: "Red" }));
    const blue = background(canvas.getByRole("region", { name: "Blue" }));
    const none = background(
      canvas.getByRole("region", { name: "No cover (neutral)" }),
    );
    await expect(red).not.toBe("rgba(0, 0, 0, 0)");
    await expect(red).not.toBe(blue);
    await expect(none).toBe(
      background(canvas.getByRole("region", { name: "Grey cover (neutral)" })),
    );
  },
};

export const Dark: Story = { globals: { theme: "dark" }, render: Tokens };
