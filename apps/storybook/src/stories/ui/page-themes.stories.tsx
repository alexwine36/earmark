import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = {
  title: "UI/Page themes",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

/** Switch "Reader page theme" in the toolbar: Day, Sepia, Dusk, Night. */
export const Page: Story = {
  render: () => (
    <article className="min-h-screen bg-page px-6 py-8 text-page-ink">
      <div className="mx-auto max-w-[34em] font-reading text-[19px] leading-[1.6]">
        <h1 className="mb-9 text-center text-[1.6em] font-medium">
          The River Bank
        </h1>
        <p>
          The Mole had been working very hard all the morning, spring-cleaning
          his little home.
        </p>
        <p className="indent-[1.4em] bg-page-now shadow-[0_0_0_8px_var(--page-now)]">
          Spring was moving in the air above and in the earth below and around
          him, penetrating even his dark and lowly little house.
        </p>
        <p className="indent-[1.4em] text-page-muted">
          It was small wonder, then, that he suddenly flung down his brush.
        </p>
      </div>
    </article>
  ),
};
