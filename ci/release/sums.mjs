// The release's `SHA256SUMS` (plan P5, D8), for release.yml's `publish` job:
//
//   node ci/release/sums.mjs <x.y.z> <dir> > SHA256SUMS
//
// `<dir>` holds the three install bundles of version `<x.y.z>`, downloaded from the draft under
// their asset names, and nothing else: `Jarvis_<v>_aarch64.app.tar.gz` (Mac),
// `Jarvis_<v>_amd64.AppImage` (Linux and WSL) and `Jarvis_<v>_x64-setup.exe` (Windows). These are
// the names `site/install.sh` and `site/install.ps1` look for, each with an anchored pattern.
// Each line is `<64 lowercase hex>  <name>` (two spaces, as `sha256sum` writes it), LF only,
// sorted by name. A missing bundle, or any other file, fails the command and prints nothing, so a
// half file is never uploaded.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = /^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/;

/** The bundle names of `version`, one per system the install scripts serve. */
export function bundleNames(version) {
  if (!VERSION.test(version)) throw new Error(`the version ${JSON.stringify(version)} is not x.y.z`);
  return [`Jarvis_${version}_aarch64.app.tar.gz`, `Jarvis_${version}_amd64.AppImage`, `Jarvis_${version}_x64-setup.exe`];
}

/** One line of `SHA256SUMS`: `<64 lowercase hex>  <name>` and LF, as `sha256sum` writes it. */
export function sumLine(name, bytes) {
  return `${createHash("sha256").update(bytes).digest("hex")}  ${name}\n`;
}

/** `SHA256SUMS` of `files` (`{ name, bytes }`), which must be exactly the bundles of `version`. */
export function sums(version, files) {
  const wanted = bundleNames(version);
  const names = files.map((file) => file.name);
  const problems = [
    ...wanted.filter((name) => !names.includes(name)).map((name) => `no ${name}`),
    ...names.filter((name) => !wanted.includes(name)).map((name) => `${name} is no install bundle of ${version}`),
  ];
  if (problems.length > 0) throw new Error(problems.join("; "));
  return (
    [...files]
      .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
      .map(({ name, bytes }) => sumLine(name, bytes))
      .join("")
  );
}

function main([version, dir, ...rest]) {
  if (!version || !dir || rest.length > 0) throw new Error("usage: node ci/release/sums.mjs <x.y.z> <dir>");
  const files = readdirSync(dir).map((name) => {
    const path = join(dir, name);
    if (!statSync(path).isFile()) throw new Error(`${name} is not a file`);
    return { name, bytes: readFileSync(path) };
  });
  process.stdout.write(sums(version, files));
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`sums: ${error.message}`);
    process.exit(1);
  }
}
