// The dev server of the engine's dev-server tests (a Setup's dev server): it
// listens on 127.0.0.1 at the port its first argument names (4100 without one), and appends
// its pid to `served.pids` in its folder, so a test counts the servers that started and ends
// each one by its pid.
import { appendFileSync } from "node:fs";
import { createServer } from "node:http";

const port = Number(process.argv[2] ?? 4100);
appendFileSync("served.pids", `${process.pid}\n`);
createServer((_, response) => response.end("ok\n")).listen(port, "127.0.0.1");
