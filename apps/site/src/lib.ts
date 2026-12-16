import { getCollection } from "astro:content";
import { buttonVariants } from "@repo/ui/components/button";
import { cn } from "@repo/ui/lib/utils";
import { newestFirst } from "./releases";

// Apart from releases.ts, which content.config.ts and the tests load without astro:content.

export const github = "https://github.com/alexwine36/earmark";

/** The image's releases, newest first. */
export const releases = async () =>
  (await getCollection("releases")).sort((a, b) => newestFirst(a.id, b.id));

/** The app's Button classes, merged as its Button merges them (so `pill` stays round). */
export const button = (...args: Parameters<typeof buttonVariants>) =>
  cn(buttonVariants(...args));
