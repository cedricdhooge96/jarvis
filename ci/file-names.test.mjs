// No two files of the repository differ only in the case of their path. macOS and Windows
// check out on a file system that ignores case, so `ui/Columns.tsx` beside `ui/columns.ts`
// is one file there: an import of `./Columns` then reads `columns.ts`, and the Mac and
// Windows builds break while Linux's pass (2026-12-02, after issue #60).
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";

/** The groups of tracked paths that are one path when case is ignored, each sorted. */
export function caseClashes(paths) {
  const byFolded = new Map();
  for (const path of paths) {
    const folded = path.toLowerCase();
    byFolded.set(folded, [...(byFolded.get(folded) ?? []), path]);
  }
  return [...byFolded.values()].filter((group) => group.length > 1).map((group) => group.toSorted());
}

test("caseClashes finds paths that differ only in case, a folder's too", () => {
  assert.deepEqual(caseClashes(["ui/Columns.tsx", "ui/columns.ts", "ui/Pane.tsx"]), []);
  assert.deepEqual(caseClashes(["ui/Columns.ts", "ui/columns.ts", "ui/Pane.tsx"]), [["ui/Columns.ts", "ui/columns.ts"]]);
  assert.deepEqual(caseClashes(["Docs/a.md", "docs/a.md"]), [["Docs/a.md", "docs/a.md"]]);
});

test("caseClashes also catches a module and its import that differ only in case", () => {
  // `Columns.tsx` and `columns.ts` resolve to one module name, `./Columns`: compare without the extension too.
  const stems = (paths) => paths.map((path) => path.replace(/\.(tsx?|jsx?|mjs|cjs)$/, ""));
  assert.deepEqual(caseClashes(stems(["ui/Columns.tsx", "ui/columns.ts"])), [["ui/Columns", "ui/columns"]]);
});

test("no two tracked files differ only in case, with or without a script's extension", () => {
  const tracked = execFileSync("git", ["ls-files", "-z"], { encoding: "utf8" }).split("\0").filter(Boolean);
  assert.deepEqual(caseClashes(tracked), [], "paths that are one file on macOS and Windows");
  const stems = tracked.filter((path) => /\.(tsx?|jsx?|mjs|cjs)$/.test(path)).map((path) => path.replace(/\.(tsx?|jsx?|mjs|cjs)$/, ""));
  const clashes = caseClashes([...new Set(stems)]);
  assert.deepEqual(clashes, [], "modules whose import names are one on macOS and Windows");
});
