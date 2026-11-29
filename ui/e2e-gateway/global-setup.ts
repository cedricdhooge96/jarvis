import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { BINARIES, REPO } from "./engine.ts";

/**
 * Builds the production UI the gateway serves (`ui/dist`, as a bundle carries it: no dev seam, the
 * real CSP's constraints), so a run never serves a stale build, and checks the binaries are built.
 */
export default function globalSetup(): void {
  for (const [what, path] of Object.entries(BINARIES)) {
    if (!existsSync(path)) {
      throw new Error(`no ${what} at ${path}: run \`cargo build -p jarvis-engine -p testkit --bins --locked\``);
    }
  }
  execFileSync("npm", ["run", "build"], { cwd: join(REPO, "ui"), stdio: "inherit" });
}
