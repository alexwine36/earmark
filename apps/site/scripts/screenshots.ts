// The homepage's screenshots, taken from the built Storybook (apps/storybook, built first by
// turbo) so they show the UI as it is. Written to src/assets/screens/, which git ignores.
import { mkdir } from "node:fs/promises";
import { chromium } from "playwright";

// Stories without a play function, so nothing is clicked before the picture.
const shots = {
  library: "screens-library--large",
  "book-page": "screens-book-page--with-cover-dark",
  player: "screens-book--listen-dark",
};

const root = new URL("../../storybook/storybook-static/", import.meta.url);
if (!(await Bun.file(new URL("iframe.html", root)).exists()))
  throw new Error(
    "No Storybook build: run `bun run build` in apps/storybook first.",
  );

const server = Bun.serve({
  port: 0,
  fetch: (req) =>
    new Response(Bun.file(new URL(`.${new URL(req.url).pathname}`, root))),
});
const out = new URL("../src/assets/screens/", import.meta.url);
await mkdir(out, { recursive: true });

const browser = await chromium.launch();
try {
  const page = await browser.newPage({
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 2,
    reducedMotion: "reduce",
  });
  for (const [name, id] of Object.entries(shots)) {
    await page.goto(`${server.url}iframe.html?id=${id}&viewMode=story`);
    // Attached, not visible: the reader and the player are a fixed full-screen layer, so the
    // story's own wrapper has no size.
    await page.waitForSelector("#storybook-root > *", { state: "attached" });
    // Covers and fonts in, before the picture.
    await page.waitForFunction(
      async () =>
        (await document.fonts.ready) &&
        [...document.images].every((i) => i.complete),
    );
    await page.screenshot({ path: new URL(`${name}.png`, out).pathname });
  }
} finally {
  await browser.close();
  server.stop();
}
