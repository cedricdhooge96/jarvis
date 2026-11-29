// The publish-time fill of `site/` (plan P5, D21), for release.yml and pages.yml:
//
//   JARVIS_SLUG=<owner>/<name> [JARVIS_SITE=https://…] node ci/release/fill.mjs <out dir> <file>...
//
// Writes each file into `<out dir>` under its own name, with `__JARVIS_SLUG__` replaced by the
// repository the releases come from and `__JARVIS_SITE__` by the install page's address. The
// committed files name no repository and no address (no slug in a committed file, F9). The slug
// must pass the scripts' own check (`[A-Za-z0-9-]+/[A-Za-z0-9_.-]+`), and the address must be
// `https://` with no character a shell or PowerShell line would read. A file that keeps a
// placeholder with no value fails the command, and then no file is written.
import { mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";

const SLUG = /^[A-Za-z0-9-]+\/[A-Za-z0-9_.-]+$/;
const SITE = /^https:\/\/[A-Za-z0-9.-]+(?::[0-9]+)?(?:\/[A-Za-z0-9._~-]+)*$/;

/** `text` with its placeholders filled; throws on a bad value or a placeholder left over. */
export function fill(text, { slug, site } = {}) {
  let out = text;
  if (slug !== undefined) {
    if (!SLUG.test(slug)) throw new Error(`the slug ${JSON.stringify(slug)} is not <owner>/<name>`);
    out = out.replaceAll("__JARVIS_SLUG__", slug);
  }
  if (site !== undefined) {
    const bare = site.replace(/\/$/, "");
    if (!SITE.test(bare)) throw new Error(`the site ${JSON.stringify(site)} is not an https:// address`);
    out = out.replaceAll("__JARVIS_SITE__", bare);
  }
  const left = [...new Set(out.match(/__JARVIS_[A-Z]+__/g) ?? [])];
  if (left.length > 0) throw new Error(`no value for ${left.join(", ")}`);
  return out;
}

function main([outDir, ...files]) {
  if (!outDir || files.length === 0) throw new Error("usage: node ci/release/fill.mjs <out dir> <file>...");
  const values = {
    slug: process.env.JARVIS_SLUG || undefined,
    site: process.env.JARVIS_SITE || undefined,
  };
  const filled = files.map((file) => {
    try {
      return [basename(file), fill(readFileSync(file, "utf8"), values)];
    } catch (error) {
      throw new Error(`${file}: ${error.message}`);
    }
  });
  mkdirSync(outDir, { recursive: true });
  for (const [name, text] of filled) writeFileSync(join(outDir, name), text);
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`fill: ${error.message}`);
    process.exit(1);
  }
}
