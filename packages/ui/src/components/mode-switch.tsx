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
      <button
        type="button"
        aria-disabled={unavailable ? true : undefined}
        onClick={() => (unavailable ? setExplained(true) : onSwitch())}
        className={cn(
          "inline-flex h-12 items-center gap-2 rounded-full pr-5 pl-4 font-semibold shadow-[0_6px_20px_-6px_oklch(0_0_0/0.5)] outline-none transition-transform duration-150 ease-out-quint focus-visible:ring-[3px] focus-visible:ring-ring/50 active:scale-[0.97]",
          unavailable
            ? "bg-muted text-muted-foreground"
            : "bg-primary text-primary-foreground",
        )}
      >
        <Icon className="size-[22px]" />
        {unavailable ? `${label} · ${unavailable.label}` : label}
      </button>
    </div>
  );
}
