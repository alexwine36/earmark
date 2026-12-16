import react from "@astrojs/react";
import starlight from "@astrojs/starlight";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "astro/config";

// GitHub Pages serves the repository's site at /earmark/.
export default defineConfig({
  site: "https://alexwine36.github.io",
  base: "/earmark",
  vite: { plugins: [tailwindcss()] },
  // React only renders @repo/ui components to HTML at build time: no React on the page.
  integrations: [
    react(),
    starlight({
      title: "Earmark",
      favicon: "/favicon.svg",
      description:
        "Read an ebook and listen to its audiobook, and switch at the same paragraph.",
      social: [
        {
          icon: "github",
          label: "GitHub",
          href: "https://github.com/alexwine36/earmark",
        },
      ],
      customCss: ["./src/styles/site.css"],
      components: { ThemeProvider: "./src/components/ThemeProvider.astro" },
      sidebar: [
        {
          label: "Start",
          items: ["docs/install", "docs/library", "docs/upgrade"],
        },
        { label: "Sign-in", items: ["docs/sign-in", "docs/authentik"] },
        {
          label: "Reference",
          items: [
            "docs/configuration",
            "docs/faq",
            { label: "What's new", link: "/docs/releases/" },
          ],
        },
      ],
    }),
  ],
});
