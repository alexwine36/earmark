import { defineCollection } from "astro:content";
import { docsLoader } from "@astrojs/starlight/loaders";
import { docsSchema } from "@astrojs/starlight/schema";
import { z } from "astro/zod";
import { releasesLoader } from "./releases";

export const collections = {
  docs: defineCollection({ loader: docsLoader(), schema: docsSchema() }),
  releases: defineCollection({
    loader: releasesLoader,
    schema: z.object({
      date: z.string().optional(),
      sections: z.array(
        z.object({
          title: z.string(),
          entries: z.array(
            z.object({
              upgrade: z.boolean(),
              summary: z.string(),
              details: z.string(),
            }),
          ),
        }),
      ),
    }),
  }),
};
