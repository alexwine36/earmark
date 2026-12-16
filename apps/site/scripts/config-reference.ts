// The configuration page, generated from .env.example so the two can't disagree:
// `bun run config-reference` rewrites it, and `bun run test:site-drift` fails when it's stale.

const VAR = /^#? ?([A-Z][A-Z0-9_]*)=/;

type Entry = { vars: string[]; lines: string[]; text: string[] };

/**
 * Each variable with the comment above it; one with no comment of its own joins the one
 * before. The comment before the first blank line is the file's own intro.
 */
export function parse(env: string): { intro: string[]; entries: Entry[] } {
  let intro: string[] | undefined;
  const entries: Entry[] = [];
  let comment: string[] = [];
  let joinable = false;
  for (const line of env.split("\n")) {
    const v = line.match(VAR);
    const last = entries.at(-1);
    if (v) {
      const text = line.replace(/^# ?/, "");
      if (joinable && last) {
        last.vars.push(v[1]);
        last.lines.push(text);
      } else entries.push({ vars: [v[1]], lines: [text], text: comment });
      comment = [];
      joinable = true;
    } else if (line.startsWith("#")) {
      comment.push(line.replace(/^# ?/, ""));
      joinable = false;
    } else {
      intro ??= comment;
      comment = [];
      joinable = false;
    }
  }
  return { intro: intro ?? [], entries };
}

/** Comment lines as one Markdown paragraph: `<…>` outside code spans would be read as HTML. */
const prose = (lines: string[]) =>
  lines
    .join(" ")
    .split("`")
    .map((s, i) => (i % 2 ? s : s.replaceAll("<", "&lt;")))
    .join("`");

export function render(env: string): string {
  const { intro, entries } = parse(env);
  const sections = entries.map(
    (e) => `## ${e.vars.map((n) => `\`${n}\``).join(", ")}

${prose(e.text)}

\`\`\`sh
${e.lines.join("\n")}
\`\`\`
`,
  );
  return `---
title: Configuration
description: Every environment variable the server reads, with its default.
---

<!-- Generated from .env.example by \`bun run config-reference\` in apps/site: edit that file. -->

Every setting is an environment variable, set in \`compose.yaml\` or in an \`.env\` file (the [latest release](https://github.com/alexwine36/earmark/releases/latest)'s \`.env.example\` lists them all). ${prose(intro)}

${sections.join("\n")}`;
}

if (import.meta.main) {
  const env = await Bun.file(
    new URL("../../../.env.example", import.meta.url),
  ).text();
  await Bun.write(
    new URL("../src/content/docs/docs/configuration.md", import.meta.url),
    render(env),
  );
}
