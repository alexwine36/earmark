// Fails when a tracked file is in no job's package and no [ci] glob of monochange.toml. `earmark`
// (path ".") owns every file, so monochange's own fail-safe for unowned files never fires and
// such a file would run no CI job. Bun.Glob is stricter than monochange's matcher (`*` stops
// at `/` here), so a file it covers, monochange covers too.
import { $, Glob } from "bun";
import config from "../monochange.toml";

const { package: packages, ci } = config;
const jobs = Object.values(ci.jobs);
// A package counts only when a job lists it: one no job names runs nothing.
const inJobs = new Set(
  jobs.flatMap((job) => job.packages ?? []).map((p) => p.name ?? p),
);
const globs = [
  ...[...inJobs].map((name) => `${packages[name].path}/**`),
  ...ci.run_everything.paths,
  ...ci.ignore.paths,
  ...jobs.flatMap((job) => job.paths ?? []),
].map((g) => new Glob(g));

const files = (await $`git ls-files`.text()).split("\n").filter(Boolean);
const missed = files.filter((f) => !globs.some((g) => g.match(f)));
if (missed.length > 0) {
  console.error(
    `No CI job covers these files. Add each to a job's packages or paths, [ci.run_everything].paths or [ci.ignore].paths in monochange.toml:\n${missed.join("\n")}`,
  );
  process.exit(1);
}
