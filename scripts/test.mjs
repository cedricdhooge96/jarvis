// `npm test`: the repository's tests, by Node's own runner over one list of globs.
import { spawnSync } from "node:child_process";

const GLOBS = ["ci/**/*.test.mjs", "fixtures/**/*.test.js", "e2e-app/*.test.mjs", "scripts/*.test.mjs"];

// Linux only (the user's ruling, 2026-11-15): e2e-app's tests test the e2e harness (its
// sites' symlinks, shell stubs and /proc reads), which runs on Linux alone, and the e2e specs
// are not ported to Windows (phase 4 plan, Task 8; design call 5). Windows leaves them out.
const LINUX_ONLY = "e2e-app/*.test.mjs";

const globs = process.platform === "win32" ? GLOBS.filter((glob) => glob !== LINUX_ONLY) : GLOBS;
// Node expands the globs itself, so no shell's quoting is involved.
const run = spawnSync(process.execPath, ["--test", ...globs], { stdio: "inherit" });
process.exit(run.status ?? 1);
