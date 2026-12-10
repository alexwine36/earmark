import { Button } from "@repo/ui/components/button";
import { cn } from "@repo/ui/lib/utils";
import { BookOpen, Headphones } from "lucide-react";
import { useState } from "react";

type ModeSwitchProps = {
  /** The mode a tap switches to: "listen" in the reader, "read" in the player. */
  to: "listen" | "read";
  /** Set when the switch can't happen; a tap explains why instead of switching. */
  unavailable?: { label: string; reason: string };
  onSwitch: () => void;
};

/** The Read / Listen pill (docs/ux.md, "The switch moment"). */
export function ModeSwitch({ to, unavailable, onSwitch }: ModeSwitchProps) {
  const [explained, setExplained] = useState(false);
  const Icon = to === "listen" ? Headphones : BookOpen;
  const label = to === "listen" ? "Listen" : "Read";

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
        className={cn(
          "h-12 rounded-full pr-5 pl-4 font-semibold shadow-[0_6px_20px_-6px_oklch(0_0_0/0.5)] transition-transform duration-150 ease-out-quint active:scale-[0.97] [&_svg:not([class*='size-'])]:size-[22px]",
          unavailable && "bg-muted text-muted-foreground hover:bg-muted",
        )}
      >
        <Icon />
        {unavailable ? `${label} · ${unavailable.label}` : label}
      </Button>
    </div>
  );
}
