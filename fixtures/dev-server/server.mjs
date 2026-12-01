// The dev server of the engine's dev-server tests (a Setup's dev server): it
// listens on 127.0.0.1 at the port its first argument names (4100 without one), and appends
// its pid to `served.pids` in its folder, so a test counts the servers that started and ends
// each one by its pid. A second argument plays a server that does not come up (issue #9):
// `fails` prints a build's lines to stdout, as Maven does, and one to stderr, and exits 1;
// `never` prints its lines and runs on without listening, as a slow build does.
import { appendFileSync } from "node:fs";
import { createServer } from "node:http";

const port = Number(process.argv[2] ?? 4100);
const mode = process.argv[3];
appendFileSync("served.pids", `${process.pid}\n`);
if (mode === "fails") {
  process.stdout.write("[INFO] Scanning for projects...\n[ERROR] BUILD FAILURE\n");
  process.stderr.write("warning: the build cache is cold\n");
  process.exitCode = 1;
} else if (mode === "never") {
  process.stdout.write("[INFO] Compiling 12 source files\n");
  process.stderr.write("Resolving dependencies\n");
  setInterval(() => {}, 60_000);
} else {
  createServer((_, response) => response.end("ok\n")).listen(port, "127.0.0.1");
}
