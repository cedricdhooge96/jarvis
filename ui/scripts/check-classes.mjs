// The class-string check (Plan B, Task 2): a `className` string literal of three or more
// classes that appears in two files under `src/components/` (outside the `ui/` library) is a
// primitive waiting to be extracted (`.claude/rules/ui-components.md`). It catches repeats
// across files only; a one-off string inside one file is review work.
//
//   node scripts/check-classes.mjs
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const ui = fileURLToPath(new URL("..", import.meta.url));
const components = join(ui, "src", "components");
const library = join(components, "ui");

/** The component sources: `.tsx` under `src/components/`, without the library and the tests. */
function sources(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      return path === library ? [] : sources(path);
    }
    return entry.name.endsWith(".tsx") && !entry.name.endsWith(".test.tsx") ? [path] : [];
  });
}

/** Every string literal inside a `className` attribute's value (a ternary's branches too). */
function classStrings(path) {
  const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const found = [];
  const collect = (node) => {
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) {
      found.push(node.text);
    }
    ts.forEachChild(node, collect);
  };
  const visit = (node) => {
    if (ts.isJsxAttribute(node) && node.name.getText(source) === "className" && node.initializer) {
      collect(node.initializer);
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
}

/** A class string, its classes in one order and one spacing, so a reordered copy still counts. */
function normalise(text) {
  return text.split(/\s+/).filter(Boolean).toSorted().join(" ");
}

const seen = new Map();
for (const path of sources(components)) {
  for (const text of classStrings(path)) {
    const key = normalise(text);
    if (key.split(" ").length < 3) {
      continue;
    }
    const files = seen.get(key) ?? new Set();
    files.add(relative(ui, path));
    seen.set(key, files);
  }
}

const repeats = [...seen].filter(([, files]) => files.size > 1);
for (const [key, files] of repeats) {
  console.error(`check-classes: "${key}" appears in ${[...files].join(" and ")}; extract a primitive into src/components/ui/`);
}
if (repeats.length > 0) {
  process.exit(1);
}
console.log("check-classes: no class string repeats across component files");
