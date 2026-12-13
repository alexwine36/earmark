import { Button } from "@repo/ui/components/button";
import { cn } from "@repo/ui/lib/utils";
import { BookOpen, Headphones } from "lucide-react";
import { useState } from "react";

type ModeSwitchProps = {
  /** The mode a tap switches to: "listen" in the reader, "read" in the player. */
  to: "listen" | "read";
  /** Set when the switch can't happen; a tap explains why instead of switching. */
  unavailable?: { label: string; reason: string };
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
  const [explained, setExplained] = useState(false);
  const Icon = to === "listen" ? Headphones : BookOpen;

  return (
    <div className="flex flex-col items-end gap-2">
      {unavailable && explained && (
        <p
          role="status"
          className="max-w-64 rounded-lg border bg-popover p-3 text-sm text-popover-foreground shadow-lg"
        >
          {unavailable.reason}
        </p>
      )}
      <Button
        aria-disabled={unavailable ? true : undefined}
        onClick={() => (unavailable ? setExplained(true) : onSwitch())}
        variant="pill"
        className={cn(
          "h-12 pr-5 pl-4 [&_svg:not([class*='size-'])]:size-[22px]",
          className,
          unavailable && "bg-muted text-muted-foreground hover:bg-muted",
        )}
      >
        <Icon />
        {unavailable ? `${label} · ${unavailable.label}` : label}
      </Button>
    </div>
  );
}
