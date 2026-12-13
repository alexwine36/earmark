import { Button } from "@repo/ui/components/button";
import { cn } from "@repo/ui/lib/utils";
import { BookOpen, Headphones } from "lucide-react";

type ModeSwitchProps = {
  /** The mode a tap switches to: "listen" in the reader, "read" in the player. */
  to: "listen" | "read";
  /**
   * Why the switch can't happen, in a word or two ("no audio"): the pill looks disabled but
   * still takes a tap, so `onSwitch` can explain instead of switching.
   */
  unavailable?: string;
  /** The button's text; the mode's name by default. */
  label?: string;
  onSwitch: () => void;
  className?: string;
};

/** The Read / Listen pill (docs/ux.md, "The switch moment"). */
export function ModeSwitch({
  to,
  unavailable,
  label = to === "listen" ? "Listen" : "Read",
  onSwitch,
  className,
}: ModeSwitchProps) {
  const Icon = to === "listen" ? Headphones : BookOpen;

  return (
    <Button
      aria-disabled={unavailable ? true : undefined}
      onClick={onSwitch}
      variant="pill"
      className={cn(
        "h-12 pr-5 pl-4 [&_svg:not([class*='size-'])]:size-[22px]",
        className,
        unavailable && "bg-muted text-muted-foreground hover:bg-muted",
      )}
    >
      <Icon />
      {unavailable ? `${label} · ${unavailable}` : label}
    </Button>
  );
}
