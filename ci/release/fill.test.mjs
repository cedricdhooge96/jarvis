// The publish-time fill (plan P5, D21): `fill.mjs` writes copies of `site/` files with the
// repository's slug and the install page's address in place of their placeholders. The release
// uploads the filled scripts; `pages.yml` serves the filled page and scripts.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { fill } from "./fill.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const SLUG = "owner-x/jarvis.app";
const SITE = "https://owner-x.github.io/jarvis.app";

const dirs = [];
after(() => dirs.forEach((dir) => rmSync(dir, { recursive: true, force: true })));

function temp() {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-fill-"));
  dirs.push(dir);
  return dir;
}

test("fill_puts_the_slug_and_the_site_in_place", () => {
  const text = "a __JARVIS_SLUG__ b __JARVIS_SITE__/install.sh c __JARVIS_SLUG__\r\n";
  assert.equal(fill(text, { slug: SLUG, site: SITE }), `a ${SLUG} b ${SITE}/install.sh c ${SLUG}\r\n`);
});

test("fill_drops_the_sites_last_slash", () => {
  assert.equal(fill("__JARVIS_SITE__/x", { site: `${SITE}/` }), `${SITE}/x`);
});

test("fill_refuses_a_slug_the_scripts_would_refuse", () => {
  for (const slug of ["", "owner", "owner/name/x", "own er/name", "owner/na'me", "owner/$(x)", "owner/name\n"]) {
    assert.throws(() => fill("__JARVIS_SLUG__", { slug }), /slug/, JSON.stringify(slug));
  }
});

test("fill_refuses_a_site_that_is_not_https", () => {
  for (const site of ["", "http://owner.github.io/jarvis", "https://", "https://owner.github.io/a b", "https://x/'y", "https://x/$(y)", "https://x?y"]) {
    assert.throws(() => fill("__JARVIS_SITE__", { site }), /site/, JSON.stringify(site));
  }
});

test("fill_fails_on_a_placeholder_it_has_no_value_for", () => {
  assert.throws(() => fill("__JARVIS_SITE__", { slug: SLUG }), /__JARVIS_SITE__/);
  assert.throws(() => fill("__JARVIS_OTHER__", { slug: SLUG, site: SITE }), /__JARVIS_OTHER__/);
});

test("the_command_fills_the_real_site_files_and_leaves_no_placeholder", () => {
  const out = temp();
  const files = ["site/index.html", "site/install.sh", "site/install.ps1"].map((path) => join(ROOT, path));
  const run = spawnSync(process.execPath, [join(HERE, "fill.mjs"), out, ...files], {
    encoding: "utf8",
    env: { ...process.env, JARVIS_SLUG: SLUG, JARVIS_SITE: SITE },
  });
  assert.equal(run.status, 0, run.stderr);
  for (const name of ["index.html", "install.sh", "install.ps1"]) {
    const text = readFileSync(join(out, name), "utf8");
    assert.ok(!text.includes("__JARVIS_"), `${name} keeps no placeholder`);
    assert.ok(text.includes(SLUG), `${name} names the slug`);
  }
  assert.equal(
    readFileSync(join(out, "install.sh"), "utf8"),
    readFileSync(join(ROOT, "site/install.sh"), "utf8").replace("__JARVIS_SLUG__", SLUG),
    "only the placeholder changes",
  );
});

test("the_scripts_need_no_site", () => {
  const out = temp();
  const run = spawnSync(process.execPath, [join(HERE, "fill.mjs"), out, join(ROOT, "site/install.sh"), join(ROOT, "site/install.ps1")], {
    encoding: "utf8",
    env: { ...process.env, JARVIS_SLUG: SLUG, JARVIS_SITE: "" },
  });
  assert.equal(run.status, 0, run.stderr);
});

test("the_command_writes_nothing_when_one_file_fails", () => {
  const out = temp();
  const src = temp();
  writeFileSync(join(src, "a.txt"), "__JARVIS_SLUG__");
  writeFileSync(join(src, "b.txt"), "__JARVIS_SITE__");
  const run = spawnSync(process.execPath, [join(HERE, "fill.mjs"), out, join(src, "a.txt"), join(src, "b.txt")], {
    encoding: "utf8",
    env: { ...process.env, JARVIS_SLUG: SLUG, JARVIS_SITE: "" },
  });
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /b\.txt/);
  assert.throws(() => readFileSync(join(out, "a.txt")), /ENOENT/);
});
