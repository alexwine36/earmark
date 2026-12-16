import { readdir, readFile } from "node:fs/promises";
import type { Loader } from "astro/loaders";

type Entry = {
  summary: string;
  details_markdown?: string | null;
  change_type: string;
};
type Release = {
  title: string;
  sections: { title: string; entries: Entry[] }[];
};

/** A note people must act on when they upgrade: a breaking change, or a changeset that leads with "Upgrading …". */
export const isUpgradeNote = (e: Entry) =>
  e.change_type === "breaking" || /^upgrad/i.test(e.summary);

/** Newest version first: 0.10.0 before 0.9.0. */
export const newestFirst = (a: string, b: string) =>
  b.localeCompare(a, "en", { numeric: true });

/**
 * The image's releases from src/content/releases/<version>.json (monochange's `site` output),
 * with their Markdown rendered and the upgrade notes taken out of their sections.
 */
export const releasesLoader: Loader = {
  name: "releases",
  async load({ config, store, parseData, renderMarkdown }) {
    const dir = new URL("src/content/releases/", config.root);
    const html = async (md?: string | null) =>
      md ? (await renderMarkdown(md)).html : "";
    const entry = async (e: Entry) => ({
      // One line: drop the paragraph around it.
      summary: (await html(e.summary)).replace(/^<p>|<\/p>\s*$/g, ""),
      details: await html(e.details_markdown),
    });
    store.clear();
    for (const file of await readdir(dir)) {
      if (!file.endsWith(".json")) continue;
      const id = file.slice(0, -".json".length);
      const release: Release = JSON.parse(
        await readFile(new URL(file, dir), "utf8"),
      );
      const all = release.sections.flatMap((s) => s.entries);
      const sections = await Promise.all(
        release.sections.map(async (s) => ({
          title: s.title,
          entries: await Promise.all(
            s.entries.filter((e) => !isUpgradeNote(e)).map(entry),
          ),
        })),
      );
      const day = release.title.match(/\((\d{4}-\d{2}-\d{2})\)/)?.[1];
      const data = {
        date:
          day &&
          new Date(day).toLocaleDateString("en-GB", {
            dateStyle: "long",
            timeZone: "UTC",
          }),
        upgrades: await Promise.all(all.filter(isUpgradeNote).map(entry)),
        sections: sections.filter((s) => s.entries.length > 0),
      };
      store.set({ id, data: await parseData({ id, data }) });
    }
  },
};
