import { Button } from "@repo/ui/components/button";
import { Progress } from "@repo/ui/components/progress";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from "@repo/ui/components/sheet";
import { Slider } from "@repo/ui/components/slider";
import type { Meta, StoryObj } from "@storybook/react-vite";

const meta = { title: "UI/Primitives" } satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const Buttons: Story = {
  render: () => (
    <div className="flex gap-2">
      <Button>Listen</Button>
      <Button variant="secondary">Read</Button>
      <Button variant="outline">Search again</Button>
      <Button variant="destructive">Delete</Button>
    </div>
  ),
};

export const ProgressBar: Story = {
  render: () => <Progress className="w-64" value={41} />,
};

export const TextSize: Story = {
  render: () => (
    <Slider className="w-64" defaultValue={[19]} min={15} max={30} />
  ),
};

export const BookSheet: Story = {
  render: () => (
    <Sheet>
      <SheetTrigger asChild>
        <Button variant="outline">Open book detail</Button>
      </SheetTrigger>
      <SheetContent>
        <SheetHeader>
          <SheetTitle>Middlemarch</SheetTitle>
          <SheetDescription>
            About 41% synced (9 h 50 min of 24 h).
          </SheetDescription>
        </SheetHeader>
      </SheetContent>
    </Sheet>
  ),
};
