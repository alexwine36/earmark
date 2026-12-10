import { cn } from "@repo/ui/lib/utils";
import type { ReactNode } from "react";

/** One line of status with a colored dot (docs/ux.md, `StatusLine`). */
export function StatusLine({
  dot,
  className,
  children,
}: {
  /** A background class for the dot, e.g. `bg-success`. */
  dot: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "flex items-center gap-2 text-sm text-muted-foreground",
        className,
      )}
    >
      <span className={cn("size-[7px] shrink-0 rounded-full", dot)} />
      {children}
    </div>
  );
}
