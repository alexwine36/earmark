// Fails when a tracked file is in no package and no [ci] glob of monochange.toml. `earmark`
// (path ".") owns every file, so monochange's own fail-safe for unowned files never fires and
// such a file would run no CI job. Bun.Glob is stricter than monochange's matcher (`*` stops
// at `/` here), so a file it covers, monochange covers too.
import { $, Glob } from "bun";
import config from "../monochange.toml";

const { package: packages, ci } = config;
const globs = [
  ...Object.entries(packages)
    .filter(([name]) => name !== "earmark")
    .map(([, p]) => `${p.path}/**`),
  ...ci.run_everything.paths,
  ...ci.ignore.paths,
  ...Object.values(ci.jobs).flatMap((job) => job.paths ?? []),
].map((g) => new Glob(g));

const files = (await $`git ls-files`.text()).split("\n").filter(Boolean);
const missed = files.filter((f) => !globs.some((g) => g.match(f)));
if (missed.length > 0) {
  console.error(
    `No CI job covers these files. Add each to a job's paths, [ci.run_everything].paths or [ci.ignore].paths in monochange.toml:\n${missed.join("\n")}`,
  );
  process.exit(1);
}
