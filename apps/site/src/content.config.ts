import { defineCollection } from "astro:content";
import { docsLoader } from "@astrojs/starlight/loaders";
import { docsSchema } from "@astrojs/starlight/schema";
import { z } from "astro/zod";
import { releasesLoader } from "./releases";

const entry = z.object({ summary: z.string(), details: z.string() });

export const collections = {
  docs: defineCollection({ loader: docsLoader(), schema: docsSchema() }),
  releases: defineCollection({
    loader: releasesLoader,
    schema: z.object({
      date: z.string().optional(),
      upgrades: z.array(entry),
      sections: z.array(
        z.object({ title: z.string(), entries: z.array(entry) }),
      ),
    }),
  }),
};
