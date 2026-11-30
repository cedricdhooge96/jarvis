import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { BINARIES, REPO, sweepDeadSites } from "./engine.ts";

/**
 * Builds the production UI the gateway serves (`ui/dist`, as a bundle carries it: no dev seam, the
 * real CSP's constraints), so a run never serves a stale build, and checks the binaries are built.
 * A killed earlier run's fake Tailscale proxies are ended first (each run has its own folder and
 * ports, so one left over breaks nothing; it would only live on).
 */
export default function globalSetup(): void {
  for (const [what, path] of Object.entries(BINARIES)) {
    if (!existsSync(path)) {
      throw new Error(`no ${what} at ${path}: run \`cargo build -p jarvis-engine -p testkit --bins --locked\``);
    }
  }
  sweepDeadSites();
  execFileSync("npm", ["run", "build"], { cwd: join(REPO, "ui"), stdio: "inherit" });
}
