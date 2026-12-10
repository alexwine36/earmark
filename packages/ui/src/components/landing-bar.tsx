import { Button } from "@repo/ui/components/button";
import { cn } from "@repo/ui/lib/utils";
import { type ReactNode, useEffect, useState } from "react";

type LandingBarProps = {
  /** "guessed": a close match (amber); "unresolved": the last sure point (grey). */
  tone: "guessed" | "unresolved";
  children: ReactNode;
  onEarlier?: () => void;
  onLater?: () => void;
  /** Called 8 s after the bar appears or `resetKey` last changed, not counting time with
   * the pointer or focus on it. */
  onDismiss: () => void;
  resetKey?: unknown;
  className?: string;
};

/** The bar after an uncertain switch: what happened, plus one-block nudges (docs/ux.md). */
export function LandingBar({
  tone,
  children,
  onEarlier,
  onLater,
  onDismiss,
  resetKey,
  className,
}: LandingBarProps) {
  const [hover, setHover] = useState(false);
  const [focus, setFocus] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: resetKey restarts the timer
  useEffect(() => {
    if (hover || focus) return;
    const t = setTimeout(onDismiss, 8000);
    return () => clearTimeout(t);
  }, [onDismiss, resetKey, hover, focus]);

  return (
    <div
      role="status"
      onPointerEnter={() => setHover(true)}
      onPointerLeave={() => setHover(false)}
      onFocus={() => setFocus(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) setFocus(false);
      }}
      className={cn(
        "z-50 flex items-center gap-1.5 rounded-xl border bg-popover py-2 pr-2 pl-3.5 text-popover-foreground shadow-lg animate-in fade-in-0 slide-in-from-bottom-2 duration-200 motion-reduce:slide-in-from-bottom-0",
        className,
      )}
    >
      <span
        aria-hidden
        className={cn(
          "size-2 shrink-0 rounded-full",
          tone === "guessed" ? "bg-sync-guessed" : "bg-muted-foreground",
        )}
      />
      <p className="flex-1 text-sm leading-snug">{children}</p>
      {onEarlier && (
        <Button variant="secondary" size="sm" onClick={onEarlier}>
          ‹ Earlier
        </Button>
      )}
      {onLater && (
        <Button variant="secondary" size="sm" onClick={onLater}>
          Later ›
        </Button>
      )}
    </div>
  );
}
