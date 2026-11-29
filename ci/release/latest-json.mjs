// The updater's manifest, `latest.json`, for one release (release.yml's `publish` job):
//
//   node ci/release/latest-json.mjs <release.json> <sig dir> > latest.json
//
// `<release.json>` is the release as `gh api repos/{repo}/releases/<id>` returns it (a draft too);
// `<sig dir>` holds the release's `.sig` assets, downloaded by the job under their asset names.
// Each platform's `url` is its bundle's API asset URL, not its `browser_download_url`: a private
// repository answers the latter 404 even with a token, and the former (with `Accept:
// application/octet-stream`) with or without one once public. Each `signature` is the text of the
// bundle's `.sig` (the bundler's minisign signature, read as the updater wants it).
//
// The bundles, by the names `tauri build` gives them with `createUpdaterArtifacts: true`: macOS
// `<name>.app.tar.gz`, Windows NSIS `<name>-setup.exe`, Linux `<name>.AppImage`. Anything else
// (the helpers, the `.deb`, a `.dmg`, an `.msi` and its `.sig`) is no updater bundle. Exactly one
// bundle per platform, or the command fails naming each platform it lacks or holds twice.
import { readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const TAG = /^v((?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*))$/;

/** The platforms the user's machines need (design call 4), and which asset is each one's bundle. */
const PLATFORMS = {
  "darwin-aarch64": (name) => name.endsWith(".app.tar.gz"),
  "linux-x86_64": (name) => name.endsWith(".AppImage"),
  "windows-x86_64": (name) => name.endsWith("-setup.exe"),
};

/**
 * The manifest of `release`; `signatureOf(<asset name>.sig)` is that file's text, or undefined when
 * there is none. Only an asset whose upload finished (`state: "uploaded"`) counts. `pub_date` is
 * `now`, the publish's time: the draft's `created_at` may be an earlier run's.
 */
export function latestJson(release, signatureOf, now = new Date()) {
  const tag = TAG.exec(release.tag_name ?? "");
  if (!tag) throw new Error(`the release's tag ${JSON.stringify(release.tag_name)} is not v<x.y.z>`);
  const uploaded = (release.assets ?? []).filter((asset) => asset.state === undefined || asset.state === "uploaded");
  const problems = [];
  const platforms = {};
  for (const [platform, isBundle] of Object.entries(PLATFORMS)) {
    const found = uploaded.filter((asset) => isBundle(asset.name));
    if (found.length === 0) {
      problems.push(`${platform}: no bundle`);
      continue;
    }
    if (found.length > 1) {
      problems.push(`${platform}: ${found.length} bundles (${found.map((asset) => asset.name).join(", ")})`);
      continue;
    }
    const [bundle] = found;
    const signature = signatureOf(`${bundle.name}.sig`)?.trim();
    if (!signature) {
      problems.push(`${platform}: no signature ${bundle.name}.sig`);
      continue;
    }
    platforms[platform] = { url: bundle.url, signature };
  }
  if (problems.length > 0) throw new Error(`release ${release.tag_name} cannot be updated to:\n${problems.map((line) => `  ${line}`).join("\n")}`);
  return { version: tag[1], notes: release.body ?? "", pub_date: now.toISOString(), platforms };
}

function main([releaseFile, sigDir, ...extra]) {
  if (!releaseFile || !sigDir || extra.length > 0) {
    console.error("usage: node ci/release/latest-json.mjs <release.json> <sig dir>");
    return 2;
  }
  const release = JSON.parse(readFileSync(releaseFile, "utf8"));
  const signatureOf = (name) => {
    try {
      return readFileSync(join(sigDir, name), "utf8");
    } catch (error) {
      if (error.code === "ENOENT") return undefined;
      throw error;
    }
  };
  process.stdout.write(`${JSON.stringify(latestJson(release, signatureOf), null, 2)}\n`);
  return 0;
}

/** Whether this file is the one Node runs: by real path, since `import.meta.url` resolves a symlink and `argv[1]` does not. */
function isMain() {
  if (!process.argv[1]) return false;
  try {
    return realpathSync(fileURLToPath(import.meta.url)) === realpathSync(process.argv[1]);
  } catch {
    return false;
  }
}

if (isMain()) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    console.error(`latest-json: ${error.message}`);
    process.exitCode = 1;
  }
}
