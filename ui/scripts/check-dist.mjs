// A release build of the UI carries no dev seam: no `window.__jarvisDev` hook, no fixture
// transport and no fixture data. `main.tsx` reaches them only behind `import.meta.env.DEV`, so
// Vite drops them; this proves it on the built files. Run after `npm run build`.
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const dist = fileURLToPath(new URL("../dist/", import.meta.url));
// The hook's name, an id that every fixture holds, and the dev controls of GitHub's and a host's live
// facts (`src/dev.ts`).
const MARKERS = ["__jarvisDev", "acme-demo-101", "setGithub", "setHostState", "setHostAwaited"];

const files = (await readdir(dist, { recursive: true, withFileTypes: true }))
  .filter((entry) => entry.isFile() && /\.(js|html|css|json)$/.test(entry.name))
  .map((entry) => join(entry.parentPath, entry.name));
if (!files.some((file) => file.endsWith(".js"))) {
  console.error(`check-dist: no built script under ${dist}; run \`npm run build\` first`);
  process.exit(1);
}
const found = [];
for (const file of files) {
  const text = await readFile(file, "utf8");
  for (const marker of MARKERS) {
    if (text.includes(marker)) {
      found.push(`${file}: ${marker}`);
    }
  }
}
if (found.length > 0) {
  console.error(`check-dist: the release build carries a dev seam:\n  ${found.join("\n  ")}`);
  process.exit(1);
}
console.log(`check-dist: ${files.length} built files, none carries ${MARKERS.join(", ")}`);
