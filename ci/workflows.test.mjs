// The workflow set (plan P5, D20, D21; rulings P5-R4, P5-R9, P5-R10): one set for the private and
// the public repository. Each job's runner comes from a repository variable, with GitHub's own
// runner as the default, so a repository that sets nothing never reaches a self-hosted runner;
// no file names one, and no workflow runs a fork's code with this repository's secrets.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const DIR = join(ROOT, ".github", "workflows");
const WORKFLOWS = readdirSync(DIR)
  .filter((name) => /\.ya?ml$/.test(name))
  .map((name) => ({ name, text: readFileSync(join(DIR, name), "utf8") }));

/** The hosted runner each variable falls back to: the Mac one is Apple silicon (the bundle is `aarch64`). */
const HOSTED = { RUNS_ON_LINUX: "ubuntu-24.04", RUNS_ON_MAC: "macos-15", RUNS_ON_WINDOWS: "windows-2025" };

/** A top-level block's child keys (two-space indent), e.g. the events under `on:`. */
function childKeys(text, key) {
  const lines = text.split("\n");
  const start = lines.findIndex((line) => line === `${key}:`);
  assert.ok(start >= 0, `a top-level ${key}:`);
  const keys = [];
  for (const line of lines.slice(start + 1)) {
    if (/^\S/.test(line)) break;
    const match = /^ {2}([A-Za-z_]+):/.exec(line);
    if (match) keys.push(match[1]);
  }
  return keys;
}

test("the_scan_reads_every_workflow", () => {
  const names = WORKFLOWS.map((workflow) => workflow.name);
  for (const name of ["app.yml", "cleanup.yml", "helpers.yml", "pages.yml", "release.yml"]) assert.ok(names.includes(name), name);
});

test("every_runs_on_reads_a_variable_with_a_hosted_default", () => {
  let count = 0;
  for (const { name, text } of WORKFLOWS) {
    for (const [k, line] of text.split("\n").entries()) {
      if (!/\bruns-on\b/.test(line)) continue;
      count += 1;
      const match = /^ {4}runs-on: \$\{\{ fromJSON\(vars\.(RUNS_ON_[A-Z]+) \|\| '"([a-z0-9.-]+)"'\) \}\}$/.exec(line);
      assert.ok(match, `${name}:${k + 1}: ${line.trim()}`);
      assert.ok(match[1] in HOSTED, `${name}:${k + 1}: ${match[1]} is one of ${Object.keys(HOSTED).join(", ")}`);
      assert.equal(match[2], HOSTED[match[1]], `${name}:${k + 1}: ${match[1]} falls back to ${HOSTED[match[1]]}`);
    }
  }
  assert.ok(count >= 15, `every job's runs-on is read (${count})`);
});

test("no_workflow_names_self_hosted", () => {
  for (const { name, text } of WORKFLOWS) {
    assert.ok(!/self[-_ ]?hosted/i.test(text), `${name} names a self-hosted runner: the label is a repository variable`);
  }
});

test("no_workflow_uses_pull_request_target", () => {
  for (const { name, text } of WORKFLOWS) {
    assert.ok(!/pull_request_target/.test(text), `${name}: pull_request_target runs a fork's change with this repository's secrets`);
  }
});

test("pages_publishes_on_a_release_and_by_hand_only", () => {
  const pages = WORKFLOWS.find((workflow) => workflow.name === "pages.yml")?.text;
  assert.ok(pages, "pages.yml");
  assert.deepEqual(childKeys(pages, "on"), ["release", "workflow_dispatch"]);
  assert.match(pages, /^ {2}release:\n {4}types: \[published\]$/m);
  assert.ok(!/^ {2}(push|pull_request|schedule|workflow_call):/m.test(pages));
  assert.match(pages, /vars\.JARVIS_SITE/, "the page's address is the repository variable JARVIS_SITE");
  assert.match(pages, /ci\/release\/fill\.mjs/, "the slug and the address are filled at publish time");
});

test("the_release_uploads_the_checksums_and_the_scripts", () => {
  const release = WORKFLOWS.find((workflow) => workflow.name === "release.yml").text;
  assert.match(release, /ci\/release\/sums\.mjs/);
  assert.match(release, /ci\/release\/fill\.mjs/);
  assert.match(release, /SHA256SUMS/);
  assert.match(release, /install\.sh/);
  assert.match(release, /install\.ps1/);
  assert.match(release, /JARVIS_UPDATE_REPO: \$\{\{ vars\.JARVIS_UPDATE_REPO \|\| github\.repository \}\}/);
  // The publish's own token starts no `release: published` run, so the release asks for the page by hand.
  assert.match(release, /gh workflow run pages\.yml/);
  const uploads = release.indexOf("SHA256SUMS");
  const publish = release.indexOf("--draft=false");
  assert.ok(uploads > 0 && uploads < publish, "SHA256SUMS is uploaded before the release is published");
});

/** A workflow's jobs, each as its block of lines without comments (a job is a two-space key under `jobs:`). */
function jobs(text) {
  const lines = text.split("\n");
  const start = lines.indexOf("jobs:");
  assert.ok(start >= 0, "a top-level jobs:");
  const found = new Map();
  let name;
  for (const line of lines.slice(start + 1)) {
    if (/^\S/.test(line)) break;
    const key = /^ {2}([A-Za-z0-9_-]+):\s*$/.exec(line);
    if (key) {
      name = key[1];
      found.set(name, []);
    } else if (name && !/^\s*#/.test(line)) {
      found.get(name).push(line);
    }
  }
  return new Map([...found].map(([job, block]) => [job, block.join("\n")]));
}

// Ruling P5-C3 (D8 condition 7): the signing secrets sit behind the environment `release` on the
// public repository, so each job that reads them names it.
test("each_signing_job_names_the_release_environment", () => {
  let signing = 0;
  for (const { name, text } of WORKFLOWS) {
    for (const [job, block] of jobs(text)) {
      if (!/secrets\.TAURI_SIGNING_PRIVATE_KEY/.test(block)) continue;
      signing += 1;
      assert.match(block, /^ {4}environment: release$/m, `${name}: ${job} reads the signing key without the environment release`);
    }
  }
  assert.equal(signing, 3, "bundle-linux, bundle-macos and bundle-windows sign");
});

test("only_a_job_that_starts_the_page_may_start_workflows", () => {
  const release = jobs(WORKFLOWS.find((workflow) => workflow.name === "release.yml").text);
  const starters = [...release].filter(([, block]) => /actions: write/.test(block));
  assert.deepEqual(starters.map(([job]) => job), ["pages"], "one small job holds actions: write");
  const [, block] = starters[0];
  assert.match(block, /gh workflow run pages\.yml/);
  assert.match(block, /^ {4}needs: \[?publish\]?$/m);
  assert.match(block, /^ {4}if: vars\.JARVIS_SITE != ''$/m);
  assert.ok(!/actions\/checkout|contents: write/.test(block), "no checkout and no write to the release");
  assert.ok(!/actions: write/.test(release.get("publish")), "the publish job keeps contents: write only");
});

// Task 14 review I1 (D18): the app updates with no token, so a release whose update repository
// does not answer a read with no token would strand every installed app. `prepare` checks it
// before anything is tagged or built, and before a release names another repository, that
// repository's published release (D18 condition 3: Task 19 Step 4 before Step 6).
test("the_release_checks_its_update_repository_with_no_token_before_it_builds", () => {
  const text = WORKFLOWS.find((workflow) => workflow.name === "release.yml").text;
  const prepare = jobs(text).get("prepare");
  const steps = prepare.split(/\n(?= {6}- )/);
  const at = steps.findIndex((step) => /name: The update repository answers with no token/.test(step));
  assert.ok(at >= 0, "prepare has the step");
  const step = steps[at];
  const later = steps.slice(at + 1).join("\n");
  assert.match(later, /Create the tag/, "it runs before the tag, the draft and every build job (all need prepare)");
  assert.ok(!/Create the tag|gh release create/.test(steps.slice(0, at).join("\n")), "nothing is written before it");
  assert.match(step, /curl [^\n]*"https:\/\/api\.github\.com\/repos\/\$repo"/);
  assert.match(step, /curl [^\n]*"https:\/\/api\.github\.com\/repos\/\$repo\/releases\/latest"/);
  assert.match(step, /\[ "\$repo" != "\$GITHUB_REPOSITORY" \]/, "the release check only for another repository");
  assert.match(step, /repo="\$JARVIS_UPDATE_REPO"/);
  for (const token of [/-H\b|--header/, /[Aa]uthorization/, /GH_TOKEN|GITHUB_TOKEN|github\.token|secrets\./, /\bgh /, /-u\b|--user\b|--netrc/]) {
    assert.ok(!token.test(step), `the step sends no token (${token})`);
  }
});

// A hosted ubuntu runner has no zig, cargo-zigbuild or musl-tools; the private runner image bakes
// them in. The `helpers-linux` job installs what is missing from one script, at the image's pins.
test("helpers_linux_installs_its_tools_where_the_runner_has_none", () => {
  const text = WORKFLOWS.find((workflow) => workflow.name === "helpers.yml").text;
  const job = jobs(text).get("helpers-linux");
  assert.match(job, /run: bash ci\/install-linux-tools\.sh$/m);
  assert.ok(!/is not on this runner/.test(job), "a missing tool is installed, not reported");
  assert.ok(existsSync(join(ROOT, "ci", "install-linux-tools.sh")), "the script is in the public tree too");
});

test("the_tool_script_pins_what_the_runner_image_pins", () => {
  const dockerfile = join(ROOT, "ci", "runners", "linux", "Dockerfile");
  if (!existsSync(dockerfile)) return; // the public tree leaves ci/runners out
  const image = readFileSync(dockerfile, "utf8");
  const printed = execFileSync("bash", [join(ROOT, "ci", "install-linux-tools.sh"), "--print-pins"], { encoding: "utf8" });
  const pins = Object.fromEntries(printed.trim().split("\n").map((line) => line.split(/=(.*)/s).slice(0, 2)));
  assert.equal(Object.keys(pins).length, 5);
  for (const [name, value] of Object.entries(pins)) {
    assert.ok(image.includes(`ARG ${name}=${value}\n`), `the Dockerfile pins ${name}=${value}`);
  }
});
