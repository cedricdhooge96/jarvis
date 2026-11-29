import { rmSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** Where the parity spec saves its shots, one folder per viewport (`wide`, `mid`, `narrow`, `wide-motion`). */
const SHOTS = fileURLToPath(new URL("../test-results/parity/", import.meta.url));

/**
 * Once per run, before any worker shoots (user-flow P5, parity pass 2's note): a run that takes the parity spec (named,
 * or the whole suite) empties its shot folders, so a shot whose test is gone cannot stay beside the new ones and mislead
 * a judge who reads the folder by name. A per-describe delete would race the parallel viewport workers. A run of
 * another spec alone keeps them.
 */
export default function globalSetup(): void {
  if (takesParity(process.argv)) {
    rmSync(SHOTS, { recursive: true, force: true });
  }
}

/** Playwright's options that take the next argument as their value (`--project wide`), not as a filter. */
const VALUED = new Set(["--project", "--workers", "-j", "--grep", "-g", "--grep-invert", "--reporter", "--config", "-c", "--shard", "--retries", "--timeout", "--repeat-each", "--output", "--max-failures", "--global-timeout", "--trace"]);

/**
 * Whether the run `argv` takes the parity spec (re-review 2 M6): every positional argument after `test` is a filter (a
 * file, a name, `hosts.spec.ts:12`), so the folders are emptied only with no filter (the whole suite) or one that names
 * `parity`. A name filter such as `hosts` keeps them.
 */
export function takesParity(argv: readonly string[]): boolean {
  const after = argv.slice(argv.indexOf("test") + 1);
  const filters = after.filter((arg, at) => !arg.startsWith("-") && !(at > 0 && VALUED.has(after[at - 1]!)));
  return filters.length === 0 || filters.some((arg) => arg.includes("parity"));
}
