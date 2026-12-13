import { type CSSProperties, useState } from "react";
import { cn } from "../lib/utils";

/** A hue from the title, so a book without a cover keeps the same colour everywhere. */
export function titleHue(title: string) {
  let h = 0;
  for (const c of title) h = (h * 31 + (c.codePointAt(0) ?? 0)) % 360;
  return h;
}

/**
 * A book's cover (docs/ux.md): the image, or the generated cover (title and author on a
 * colour from the title) without one or when it fails to load, at 2/3 with a 3 px radius. Square art is centred on
 * the cover's own tint: pass `tintStyle(book.tint, true)` as `style`. `progress` (0–100) draws
 * the bar along its bottom edge, 4 px or 5 px when `large`; undefined before you start.
 */
export function BookCover({
  title,
  author,
  src,
  progress,
  large,
  className,
  style,
}: {
  title: string;
  author: string;
  src?: string;
  progress?: number;
  large?: boolean;
  className?: string;
  style?: CSSProperties;
}) {
  // Which src loaded or failed, so a new src starts over at the skeleton.
  const [done, setDone] = useState<{ src: string; ok: boolean }>();
  const ok = done?.src === src ? done?.ok : undefined;
  const loaded = ok === true;
  const failed = ok === false;
  return (
    <div
      className={cn(
        "tint relative aspect-[2/3] shrink-0 overflow-hidden rounded-[3px] bg-tint @container",
        className,
      )}
      style={style}
    >
      {src && !failed ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          onLoad={() => setDone({ src, ok: true })}
          onError={() => setDone({ src, ok: false })}
          className={cn(
            "size-full object-contain",
            !loaded && "animate-pulse bg-muted",
          )}
        />
      ) : (
        <div
          aria-hidden
          style={{ background: `oklch(0.42 0.08 ${titleHue(title)})` }}
          className="flex size-full flex-col justify-between p-[8cqw] text-white"
        >
          <span className="line-clamp-5 font-reading text-[13cqw] leading-tight">
            {title}
          </span>
          <span className="line-clamp-2 text-[8cqw] opacity-80">{author}</span>
        </div>
      )}
      {progress !== undefined && (
        <div
          className={cn(
            "absolute inset-x-0 bottom-0 bg-black/30",
            large ? "h-[5px]" : "h-1",
          )}
        >
          <div
            className="h-full bg-primary"
            style={{ width: `${Math.min(100, progress)}%` }}
          />
        </div>
      )}
    </div>
  );
}
