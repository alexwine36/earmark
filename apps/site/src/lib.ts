import { getCollection } from "astro:content";
import { newestFirst } from "./releases";

/** The image's releases, newest first. */
export const releases = async () =>
  (await getCollection("releases")).sort((a, b) => newestFirst(a.id, b.id));
