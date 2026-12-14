// The workflow set (plan P5, D20, D21; rulings P5-R4, P5-R9, P5-R10). Every job runs on GitHub's
// hosted runners, named literally (the maintainer's decision, 2026-12-02): no repository variable
// picks a runner, no file names a self-hosted one, and no workflow runs a fork's code with this
// repository's secrets.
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

/** The hosted runners a job may name: the Mac one is Apple silicon (the bundle is `aarch64`). */
const HOSTED = ["ubuntu-24.04", "macos-15", "windows-2025"];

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
  for (const name of ["app.yml", "cleanup.yml", "helpers.yml", "pages.yml", "release.yml", "retry-runner.yml"]) assert.ok(names.includes(name), name);
});

test("every_runs_on_is_a_hosted_label", () => {
  let count = 0;
  for (const { name, text } of WORKFLOWS) {
    for (const [k, line] of text.split("\n").entries()) {
      if (!/\bruns-on\b/.test(line)) continue;
      count += 1;
      const match = /^ {4}runs-on: ([a-z0-9.-]+)$/.exec(line);
      assert.ok(match, `${name}:${k + 1}: ${line.trim()} is one literal label`);
      assert.ok(HOSTED.includes(match[1]), `${name}:${k + 1}: ${match[1]} is one of ${HOSTED.join(", ")}`);
    }
  }
  assert.ok(count >= 15, `every job's runs-on is read (${count})`);
});

test("the_mac_and_windows_jobs_run_on_their_hosted_runner", () => {
  for (const { name, text } of WORKFLOWS) {
    for (const [job, block] of jobs(text)) {
      if (!/^ {4}runs-on:/m.test(block)) continue; // a reusable workflow's call runs its own jobs
      const label = /^ {4}runs-on: (\S+)$/m.exec(block)?.[1];
      if (/mac/.test(job)) assert.equal(label, "macos-15", `${name}: ${job}`);
      else if (/windows/.test(job)) assert.equal(label, "windows-2025", `${name}: ${job}`);
      else assert.equal(label, "ubuntu-24.04", `${name}: ${job}`);
    }
  }
});

test("no_workflow_reads_a_runner_variable_or_names_self_hosted", () => {
  for (const { name, text } of WORKFLOWS) {
    assert.ok(!/RUNS_ON_/.test(text), `${name} reads a runner variable: every job runs on GitHub's hosted runners`);
    assert.ok(!/self[-_ ]?hosted/i.test(text), `${name} names a self-hosted runner`);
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
// does not answer a read with no token would strand every installed app. The first job, `bump`,
// checks it before anything is pushed, tagged or built, and before a release names another
// repository, that repository's published release (D18 condition 3: Task 19 Step 4 before Step 6).
test("the_release_checks_its_update_repository_with_no_token_before_it_builds", () => {
  const text = WORKFLOWS.find((workflow) => workflow.name === "release.yml").text;
  const all = jobs(text);
  const bump = all.get("bump");
  const steps = bump.split(/\n(?= {6}- )/);
  const at = steps.findIndex((step) => /name: The update repository answers with no token/.test(step));
  assert.ok(at >= 0, "bump has the step");
  const step = steps[at];
  const later = steps.slice(at + 1).join("\n");
  assert.match(later, /node ci\/release\/bump\.mjs/, "it runs before the push to main");
  assert.ok(!/bump\.mjs|git push|Create the tag|gh release create/.test(steps.slice(0, at).join("\n")), "nothing is written before it");
  assert.ok(!/^ {4}needs:/m.test(bump), "bump is the first job");
  assert.match(all.get("prepare"), /^ {4}needs: bump$/m, "the tag, the draft and every build job come after it (all need prepare)");
  assert.match(step, /curl [^\n]*"https:\/\/api\.github\.com\/repos\/\$repo"/);
  assert.match(step, /curl [^\n]*"https:\/\/api\.github\.com\/repos\/\$repo\/releases\/latest"/);
  assert.match(step, /\[ "\$repo" != "\$GITHUB_REPOSITORY" \]/, "the release check only for another repository");
  assert.match(step, /repo="\$JARVIS_UPDATE_REPO"/);
  for (const token of [/-H\b|--header/, /[Aa]uthorization/, /GH_TOKEN|GITHUB_TOKEN|github\.token|secrets\./, /\bgh /, /-u\b|--user\b|--netrc/]) {
    assert.ok(!token.test(step), `the step sends no token (${token})`);
  }
});

// GitHub gives `needs.<job>.outputs` an empty string in a job that does not list `<job>` in its
// `needs`, with no error; an empty checkout `ref` then checks out `GITHUB_SHA`.
test("a job reads only the outputs of the jobs it needs", () => {
  for (const { name, text } of WORKFLOWS) {
    for (const [job, block] of jobs(text)) {
      const needs = needsIn(block);
      for (const [, read] of block.matchAll(/needs\.([A-Za-z0-9_-]+)\.outputs/g)) {
        assert.ok(needs.includes(read), `${name}: ${job} reads needs.${read} without needing ${read}`);
      }
    }
  }
});

// A missed checkout or guard would build the old version under the new tag, with no error.
test("the_release_builds_the_bump_jobs_commit_everywhere", () => {
  const release = jobs(WORKFLOWS.find((workflow) => workflow.name === "release.yml").text);
  assert.match(release.get("bump"), /^ {6}sha: \$\{\{ steps\.commit\.outputs\.sha \}\}$/m);
  assert.match(release.get("prepare"), /^ {6}sha: \$\{\{ needs\.bump\.outputs\.sha \}\}$/m, "prepare passes the commit on");
  let checkouts = 0;
  let guarded = 0;
  for (const [job, block] of release) {
    if (job === "bump") continue;
    assert.ok(!/GITHUB_SHA|github\.sha/.test(block), `release.yml: ${job} reads GITHUB_SHA, the commit before the bump`);
    const from = job === "prepare" ? "needs.bump.outputs.sha" : "needs.prepare.outputs.sha";
    for (const step of block.split(/\n(?= {6}- )/).filter((step) => /uses: actions\/checkout@/.test(step))) {
      checkouts += 1;
      assert.ok(step.includes(`ref: \${{ ${from} }}`), `release.yml: ${job}'s checkout names ${from}`);
    }
    if (/draft-guard\.mjs/.test(block)) {
      guarded += 1;
      assert.ok(block.includes(`RELEASE_SHA: \${{ ${from} }}`), `release.yml: ${job} runs draft-guard without RELEASE_SHA from ${from}`);
    }
  }
  assert.equal(checkouts, 5, "prepare, the three bundle jobs and publish check out");
  assert.equal(guarded, 5, "prepare, the three bundle jobs and publish run the guard");
  assert.match(release.get("prepare"), /-f sha="\$RELEASE_SHA"/, "the tag goes on the release's commit");
  assert.match(release.get("helpers"), /^ {6}sha: \$\{\{ needs\.prepare\.outputs\.sha \}\}$/m, "the helpers build it too");

  const helpers = WORKFLOWS.find((workflow) => workflow.name === "helpers.yml").text;
  assert.match(helpers, /^ {2}RELEASE_SHA: \$\{\{ inputs\.sha \|\| github\.sha \}\}$/m);
  const helperCheckouts = helpers.split(/\n(?= {6}- )/).filter((step) => /uses: actions\/checkout@/.test(step));
  assert.equal(helperCheckouts.length, 2);
  for (const step of helperCheckouts) assert.ok(step.includes("ref: ${{ inputs.sha || github.sha }}"), step);
});

test("the_release_dispatch_bumps_and_pushes_a_fast_forward_only", () => {
  const text = WORKFLOWS.find((workflow) => workflow.name === "release.yml").text;
  assert.match(text, /^ {6}bump:\n(?: {8}.*\n)*? {8}type: choice\n {8}options: \[minor, patch, major, none\]\n {8}default: minor$/m);
  assert.match(text, /^ {6}version:\n(?: {8}.*\n)*? {8}type: string$/m);
  assert.match(text, /^ {6}skip_app_check:\n(?: {8}.*\n)*? {8}type: boolean\n {8}default: false$/m);
  const bump = jobs(text).get("bump");
  assert.match(bump, /^ {6}actions: read$/m, "it lists main's app runs");
  assert.match(bump, /^ {6}contents: write$/m, "it pushes the version commit");
  assert.match(bump, /node ci\/release\/bump\.mjs/);
  assert.ok(!/--force|push -f|persist-credentials: true/.test(bump), "no force push and no credentials left in .git/config");
  for (const [job, block] of jobs(text)) {
    for (const line of block.split("\n").filter((line) => /\$\{\{ inputs\./.test(line))) {
      assert.match(line, /^ {10}[A-Z_]+: \$\{\{ inputs\.[a-z_]+ \}\}$/, `release.yml: ${job} passes an input through env only: ${line.trim()}`);
    }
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

// CI speed, Task 1 (the user's choices of 2026-11-29). The job graph of app.yml: what runs on which push.
const APP = WORKFLOWS.find((workflow) => workflow.name === "app.yml").text;
const APP_JOBS = jobs(APP);

/** The `if:` of a job as one expression, without the `${{ }}`. */
function condition(job) {
  const match = /^ {4}if: (.+)$/m.exec(APP_JOBS.get(job));
  assert.ok(match, `${job} has an if`);
  return match[1].replace(/^\$\{\{\s*/, "").replace(/\s*\}\}$/, "");
}

/** Evaluates the small subset of expression syntax the `if:`s here use (`==`, `&&`, `||`, `!`, parentheses, two contexts). */
function evaluate(expression, { event, ref }) {
  const js = expression.replace(/!cancelled\(\)/g, "true").replace(/github\.event_name/g, JSON.stringify(event)).replace(/github\.ref/g, JSON.stringify(ref)).replace(/==/g, "===");
  assert.ok(/^(?:[\s()!]|&&|\|\||===|true|"[^"]*"|'[^']*')+$/.test(js), `only the known tokens are left: ${js}`);
  return new Function(`return (${js});`)();
}

test("windows_runs_on_a_push_to_main_and_on_dispatch_only", () => {
  const expression = condition("windows");
  const runs = (event, ref) => evaluate(expression, { event, ref });
  assert.equal(runs("push", "refs/heads/main"), true);
  assert.equal(runs("workflow_dispatch", "refs/heads/main"), true);
  assert.equal(runs("workflow_dispatch", "refs/heads/feat/x"), true, "a dispatch from a branch builds the bundles, and the Windows gates run first");
  assert.equal(runs("push", "refs/heads/feat/ci-speed"), false);
  assert.equal(runs("push", "refs/heads/feat/main"), false);
  assert.match(expression, /!cancelled\(\)/, "a red Linux job still leaves the Windows result");
  assert.match(APP_JOBS.get("windows"), /^ {4}needs: \[rust, ui, e2e-app\]$/m, "after the Linux jobs, never beside them");
});

// CI speed, Task 7 (2026-11-29): the old `ubuntu` job's Rust half and UI half run as two jobs side by
// side, so the push waits for the longer one and not for their sum.

test("needs_reads_the_inline_and_the_block_forms_and_refuses_the_rest", () => {
  assert.deepEqual(needsIn("    needs: a\n    runs-on: x"), ["a"]);
  assert.deepEqual(needsIn("    needs: [a, b]\n    runs-on: x"), ["a", "b"]);
  assert.deepEqual(needsIn("    needs:\n      - rust\n      - ui\n    runs-on: x"), ["rust", "ui"], "a block list is read, not taken for no needs");
  assert.deepEqual(needsIn("    runs-on: x"), []);
  assert.throws(() => needsIn("    needs: ${{ fromJSON(x) }}\n"), /needs/, "a form it cannot read is an error, not an empty list");
});

/** The jobs a job block names in `needs:`: `needs: a`, `needs: [a, b]` or a block list. Any other form throws, so no `needs` is read as none. */
function needsIn(block) {
  const lines = block.split("\n");
  const at = lines.findIndex((line) => /^ {4}needs:/.test(line));
  if (at < 0) return [];
  const rest = /^ {4}needs:\s*(.*)$/.exec(lines[at])[1];
  const inline = /^(?:\[([\w, -]+)\]|([\w-]+))$/.exec(rest);
  if (inline) return (inline[1] ?? inline[2]).split(",").map((name) => name.trim());
  if (rest === "") {
    const items = [];
    for (const line of lines.slice(at + 1)) {
      const item = /^ {6}- ([\w-]+)$/.exec(line);
      if (!item) break;
      items.push(item[1]);
    }
    if (items.length > 0) return items;
  }
  throw new Error(`a needs form the test cannot read: ${lines[at]}`);
}

/** The jobs a job of app.yml names in `needs:`. */
function needsOf(job) {
  return needsIn(APP_JOBS.get(job));
}

test("the_rust_gates_and_the_ui_steps_are_two_jobs_that_run_beside_each_other", () => {
  assert.ok(APP_JOBS.has("rust") && APP_JOBS.has("ui"), "a rust job and a ui job");
  assert.ok(!APP_JOBS.has("ubuntu"), "the one long job is gone: nothing runs after a name that no longer exists");
  assert.deepEqual(needsOf("rust"), [], "the rust job waits for no job");
  assert.deepEqual(needsOf("ui"), [], "the ui job waits for no job");
  assert.ok(!/^ {4}if: /m.test(APP_JOBS.get("rust")) && !/^ {4}if: /m.test(APP_JOBS.get("ui")), "both run on every push that app.yml runs for");
});

test("every_job_that_waited_for_ubuntu_waits_for_rust_and_ui", () => {
  for (const job of ["release", "windows", "bundle-windows", "bundle-macos", "helpers-release"]) {
    const needs = needsOf(job);
    assert.ok(needs.includes("rust") && needs.includes("ui"), `${job} needs both halves of the old ubuntu job (${needs})`);
  }
  for (const job of APP_JOBS.keys()) {
    for (const needed of needsOf(job)) assert.ok(APP_JOBS.has(needed), `${job} needs ${needed}, a job that exists`);
  }
});

// Each check of the old `ubuntu` job, once, in the job that has what it reads. A check in neither job
// is a dropped gate; one in both is a minute spent twice.
const CHECKS = [
  ["rustfmt", /cargo fmt --check/, "rust"],
  ["clippy", /cargo clippy --workspace --all-targets --all-features --locked -- -D warnings/, "rust"],
  ["nextest", /cargo nextest run --workspace --all-features --locked --no-fail-fast/, "rust"],
  ["doctests", /cargo test --doc --workspace --all-features --locked/, "rust"],
  ["staging the engine", /node shell\/scripts\/stage-engine\.mjs/, "rust"],
  ["the generated TypeScript is committed", /git diff --exit-code ui\/src\/protocol\/generated/, "rust"],
  ["the musl engine", /cargo check -p jarvis-engine --release --locked --target x86_64-unknown-linux-musl/, "rust"],
  ["the engine and the fakes the gateway e2e runs", /cargo build -p jarvis-engine -p testkit --bins --locked/, "rust"],
  ["the gateway e2e", /npm --prefix ui run e2e:gateway$/m, "rust"],
  ["the UI build", /npm --prefix ui run build$/m, "ui"],
  ["the repository tests", /^ {8}run: npm test$/m, "ui"],
  ["the UI checks", /npm --prefix ui run check$/m, "ui"],
  ["the UI e2e", /npm --prefix ui run e2e$/m, "ui"],
  ["no dev seam in the release UI", /npm --prefix ui run check:dist$/m, "ui"],
];

test("each_check_of_the_old_ubuntu_job_runs_in_exactly_one_of_the_two", () => {
  for (const [what, pattern, home] of CHECKS) {
    const where = ["rust", "ui"].filter((job) => pattern.test(APP_JOBS.get(job)));
    assert.deepEqual(where, [home], `${what} runs in ${home} only`);
    const count = APP_JOBS.get(home).split("\n").filter((line) => new RegExp(pattern.source, pattern.flags.replace("m", "")).test(line)).length;
    assert.equal(count, 1, `${what} runs once in ${home}`);
  }
});

test("the_rust_job_reads_the_cargo_build_and_the_ui_job_needs_no_rust", () => {
  const rust = APP_JOBS.get("rust");
  const ui = APP_JOBS.get("ui");
  // The tests write the ts-rs exports, so the diff comes after them, in the job that runs them.
  assert.ok(rust.indexOf("cargo nextest run") < rust.indexOf("git diff --exit-code ui/src/protocol/generated"), "the exports are written before they are compared");
  // The gateway e2e is the one UI-side run that needs a cargo build: its engine and fakes are this job's own builds.
  // It also needs the UI's packages and Chromium, which only this job installs for it.
  const rustSteps = steps("rust");
  const at = (pattern) => rustSteps.findIndex((step) => pattern.test(step));
  const gateway = at(/e2e:gateway/);
  assert.ok(gateway >= 0, "the gateway e2e is a step of the rust job");
  assert.ok(at(/npm --prefix ui ci/) >= 0 && at(/npm --prefix ui ci/) < gateway, "the UI's packages are installed before the gateway e2e");
  assert.ok(at(/playwright install --with-deps chromium/) >= 0 && at(/playwright install --with-deps chromium/) < gateway, "Chromium is installed before the gateway e2e");
  // The Rust gates need no UI build (stage-engine gives tauri-build an empty web root), and the gateway e2e builds its own.
  assert.ok(!/npm --prefix ui run (?:build|check|e2e)$/m.test(rust), "the rust job runs no UI check of its own");
  // The UI half reads no cargo build: no toolchain, no cache of target/, no Tauri or musl system packages.
  for (const word of [/rustup/, /cargo/, /rust-cache/, /Keep target\//, /musl/, /libwebkit2gtk/, /stage-engine/, /CARGO_/]) {
    assert.ok(!word.test(ui), `the ui job has no ${word}`);
  }
  assert.match(ui, /node-version-file: \.nvmrc/, "the ui job sets up Node");
  const all = steps("ui");
  const install = all.findIndex((step) => /playwright install --with-deps chromium/.test(step));
  const check = all.findIndex((step) => /npm --prefix ui run check$/m.test(step));
  const e2e = all.findIndex((step) => /npm --prefix ui run e2e$/m.test(step));
  assert.ok(install >= 0 && install <= check && install < e2e, "Chromium is installed before the checks and the e2e that use it");
});

/** The `- "glob"` items under `key:` in a workflow (`paths-ignore` or `paths`), comments and blank lines skipped. */
function globList(text, key) {
  const lines = text.split("\n");
  const start = lines.findIndex((line) => new RegExp(`^\\s+${key}:\\s*$`).test(line));
  assert.ok(start >= 0, `a ${key}: list`);
  const globs = [];
  for (const line of lines.slice(start + 1)) {
    if (/^\s*(#.*)?$/.test(line)) continue;
    const item = /^\s+- "([^"]+)"\s*(#.*)?$/.exec(line);
    if (!item) break;
    globs.push(item[1]);
  }
  return globs;
}

/** GitHub's filter patterns: `*` is any run of characters but `/`, `**` any run of characters. */
function matches(glob, path) {
  const source = glob.replace(/[.+^${}()|[\]\\?]/g, "\\$&").replace(/\*\*/g, "\0").replace(/\*/g, "[^/]*").replace(/\0/g, ".*");
  return new RegExp(`^${source}$`).test(path);
}

const DOCS_DOCS = WORKFLOWS.find((workflow) => workflow.name === "docs.yml")?.text;
const IGNORED = globList(APP, "paths-ignore");

/** Every file under `dir` (relative paths), without the folders no source lives in. */
function walk(dir) {
  const found = [];
  for (const entry of readdirSync(join(ROOT, dir), { withFileTypes: true })) {
    if (["node_modules", "target", ".git", "dist"].includes(entry.name)) continue;
    const path = `${dir}/${entry.name}`;
    if (entry.isDirectory()) found.push(...walk(path));
    else found.push(path);
  }
  return found;
}

test("a_docs_only_push_skips_app_yml_and_docs_yml_runs_the_root_tests_for_it", () => {
  assert.ok(DOCS_DOCS, "docs.yml carries the root test for the push app.yml skips");
  assert.deepEqual(childKeys(DOCS_DOCS, "on"), ["push"]);
  assert.deepEqual(globList(DOCS_DOCS, "paths"), IGNORED, "docs.yml runs for exactly the paths app.yml ignores: Review Focus 1");
  assert.ok(IGNORED.includes("docs/**"));
  const branches = (text) => /^ {4}branches: (.+)$/m.exec(text)?.[1];
  assert.ok(branches(APP) && branches(APP) === branches(DOCS_DOCS), "the same branches, so no docs-only push on a branch escapes both");
  const job = [...jobs(DOCS_DOCS).values()];
  assert.equal(job.length, 1, "one small job");
  assert.match(job[0], /run: npm test$/m, "the root test, as the ui job runs it");
  assert.ok(!/cargo|npm --prefix|npm ci/.test(job[0]), "it needs no build: the root tests read the repository, not a build");
});

// The hole the first version had (`**/*.md`): the engine compiles `engine/prompts/*.md` into the
// binary, so a push of only a prompt changed what the app does and ran no engine test. What the
// ignore list covers must be documentation and nothing a build or a test reads.
test("the_ignore_list_covers_no_file_a_build_or_a_test_reads", () => {
  const covered = (path) => IGNORED.find((glob) => matches(glob, path));
  for (const glob of IGNORED) assert.ok(!/^\*\*\//.test(glob), `${glob}: a pattern that reaches every folder reaches the code's Markdown`);
  // 1. Every file a Rust source embeds.
  const embedded = [];
  for (const dir of ["engine", "shell", "testkit"]) {
    for (const file of walk(dir).filter((path) => path.endsWith(".rs"))) {
      const text = readFileSync(join(ROOT, file), "utf8");
      for (const [, target] of text.matchAll(/include_(?:str|bytes)!\(\s*"([^"]+)"/g)) {
        embedded.push(join(dirname(file), target).split("\\").join("/"));
      }
    }
  }
  assert.ok(embedded.some((path) => path.startsWith("engine/prompts/")), `the scan finds the engine's prompts (${embedded.length} embedded files)`);
  for (const path of embedded) assert.ok(!covered(path), `${path} is compiled in, but the ignore list covers it (${covered(path)})`);
  // 2. Markdown that tests and builds take as input.
  for (const dir of ["engine", "shell", "testkit", "fixtures", "e2e-app", "ui", "ci", "scripts", "site"]) {
    for (const path of walk(dir).filter((file) => file.endsWith(".md"))) {
      if (path === "ui/src/components/ui/README.md") continue; // a plain document
      assert.ok(!covered(path), `${path} is not documentation: the ignore list covers it (${covered(path)})`);
    }
  }
  // 3. The matcher is not vacuous: it covers the documents and not the prompts.
  for (const path of ["docs/hud-contract.md", "CLAUDE.md", "README.md", "THIRD_PARTY.md", ".claude/rules/jarvis-app.md"]) assert.ok(covered(path), `${path} is documentation`);
  for (const path of ["engine/prompts/worker.md", "engine/tests/rater_cases/judge.md", "fixtures/rater-cases/a/README.md", "ui/src/new/NOTES.md"]) assert.ok(!covered(path), `${path} runs the full set`);
});

test("the_rust_tests_run_by_nextest_and_doctests_run_beside_them", () => {
  const pin = /^ {6}- uses: taiki-e\/install-action@([0-9a-f]{40}) # v\d+\.\d+\.\d+\n {8}with:\n {10}tool: nextest@(\d+\.\d+\.\d+)\n {10}fallback: none$/m;
  const required = /^nextest-version = "(\d+\.\d+\.\d+)"$/m.exec(readFileSync(join(ROOT, ".config", "nextest.toml"), "utf8"))?.[1];
  assert.ok(required, ".config/nextest.toml names the nextest version it needs");
  for (const job of ["rust", "windows"]) {
    const block = APP_JOBS.get(job);
    if (job === "rust") {
      const installed = pin.exec(block);
      assert.ok(installed, `${job} installs nextest through install-action, by full SHA, one version, no fallback to a compile`);
      assert.equal(installed[2], required, `${job}: the pinned nextest is the version .config/nextest.toml requires (older ones are refused)`);
      assert.ok(block.indexOf("install-action") < block.indexOf("nextest run"), `${job}: nextest is installed before it runs`);
    }
    assert.match(block, /^ {10}cargo nextest run --workspace --all-features --locked --no-fail-fast$/m, `${job} runs the tests with nextest`);
    assert.match(block, /^ {10}cargo test --doc --workspace --all-features --locked$/m, `${job}: nextest runs no doctests`);
    assert.ok(!/cargo test --workspace/.test(block), `${job} no longer runs every test binary with cargo test`);
  }
});

// install-action runs its steps in `pwsh` (PowerShell 7) on Windows. The private Windows runner has
// Windows PowerShell 5.1 only (run 46255550315: `pwsh: command not found`), the hosted one has both.
// So the Windows job installs nextest itself, from nextest's own release, in 5.1-compatible code.
test("windows_installs_nextest_from_its_release_in_windows_powershell", () => {
  const required = /^nextest-version = "(\d+\.\d+\.\d+)"$/m.exec(readFileSync(join(ROOT, ".config", "nextest.toml"), "utf8"))?.[1];
  const block = APP_JOBS.get("windows");
  assert.ok(!/install-action|\bpwsh\b|shell: pwsh/.test(block), "the Windows job needs no PowerShell 7");
  const step = steps("windows").find((text) => /^ {6}- name: Install nextest$/m.test(text));
  assert.ok(step, "a step `Install nextest` in the windows job");
  assert.match(step, /^ {8}shell: powershell -NoProfile -ExecutionPolicy Bypass -Command "\. '\{0\}'"$/m, "Windows PowerShell 5.1, the one every Windows has, with the script policy bypassed for this step");
  assert.equal(/^ {10}NEXTEST_VERSION: (\d+\.\d+\.\d+)$/m.exec(step)?.[1], required, "the version .config/nextest.toml requires (older ones are refused)");
  assert.match(step, /^ {10}NEXTEST_ZIP_SHA256: [0-9a-f]{64}$/m, "the release zip's SHA-256, pinned");
  assert.match(step, /github\.com\/nextest-rs\/nextest\/releases\/download\/cargo-nextest-\$env:NEXTEST_VERSION\/cargo-nextest-\$env:NEXTEST_VERSION-x86_64-pc-windows-msvc\.zip/, "nextest's own x86_64 release zip");
  for (const command of ["Invoke-WebRequest", "Get-FileHash", "Expand-Archive"]) assert.ok(step.includes(command), `${command} (in 5.1)`);
  assert.match(step, /-ne \$env:NEXTEST_ZIP_SHA256|-eq \$env:NEXTEST_ZIP_SHA256/, "the download is compared with the pinned hash");
  assert.ok(step.indexOf("Get-FileHash") < step.indexOf("Expand-Archive"), "the hash is checked before the archive is opened");
  assert.match(step, /--version/, "skipped when this version is already there (the runner keeps its files)");
  assert.match(step, /GITHUB_PATH/, "the folder goes on the PATH of the later steps");
  assert.ok(block.indexOf("name: Install nextest") < block.indexOf("nextest run"), "nextest is installed before it runs");
});

test("the_musl_engine_is_only_checked_on_a_push_and_helpers_builds_it", () => {
  const rust = APP_JOBS.get("rust");
  assert.match(rust, /^ {8}run: cargo check -p jarvis-engine --release --locked --target x86_64-unknown-linux-musl$/m);
  assert.ok(!/cargo build[^\n]*musl/.test(APP), "app.yml builds no musl engine: nothing reads its output");
  const helpers = WORKFLOWS.find((workflow) => workflow.name === "helpers.yml").text;
  assert.match(helpers, /cargo build -p jarvis-engine --bin jarvis-engine --release --locked --target x86_64-unknown-linux-musl/, "the helper build that ships is helpers.yml's");
});

test("every_action_is_pinned_by_full_commit_sha", () => {
  for (const { name, text } of WORKFLOWS) {
    for (const [k, line] of text.split("\n").entries()) {
      const match = /^\s*(?:- )?uses: (\S+)/.exec(line);
      if (!match || match[1].startsWith("./")) continue;
      assert.match(match[1], /^[\w.-]+\/[\w.-]+(?:\/[\w./-]+)?@[0-9a-f]{40}$/, `${name}:${k + 1}: ${match[1]}`);
    }
  }
});

// CI speed, Task 4 (the user's choices of 2026-11-29): the hosted runners' Rust cache and four
// Playwright workers. Every job runs on a hosted runner (2026-12-02), so the cache always runs.
const RUST_CACHE = /^ {6}- uses: Swatinem\/rust-cache@[0-9a-f]{40} # v\d+\.\d+\.\d+\n {8}with:\n {10}cache-bin: "false"\n {10}save-if: \$\{\{ github\.ref == 'refs\/heads\/main' \}\}$/m;

/** A job's steps, each as its own block (a step starts with `- ` at six spaces). */
function steps(job) {
  return APP_JOBS.get(job).split(/\n(?= {6}- )/);
}

test("the_linux_jobs_cache_rust", () => {
  for (const job of ["rust", "e2e-app"]) {
    const block = APP_JOBS.get(job);
    assert.match(block, RUST_CACHE, `${job}: rust-cache by full SHA, on every run, bin cache off, saved from main only`);
    const all = steps(job);
    const cache = all.findIndex((step) => /Swatinem\/rust-cache/.test(step));
    const toolchain = all.findIndex((step) => /rustup toolchain install/.test(step));
    const build = all.findIndex((step) => /cargo (?:clippy|nextest|install)|tauri build/.test(step));
    assert.ok(toolchain >= 0 && toolchain < cache, `${job}: the cache key reads the installed toolchain, so the toolchain comes first`);
    assert.ok(cache < build, `${job}: the cache is restored before the first cargo build`);
    assert.equal(all.filter((step) => /Swatinem\/rust-cache/.test(step)).length, 1, `${job}: one cache step`);
  }
});

test("the_linux_jobs_keep_target_a_folder_the_cache_saves", () => {
  for (const job of ["rust", "e2e-app"]) {
    assert.ok(!steps(job).some((step) => /Keep target\/ on the runner|ln -s[^\n]*target/.test(step)), `${job}: target/ stays a folder, which rust-cache can save (a link would store no build)`);
  }
});

test("playwright_runs_four_workers_on_the_hosted_runner", () => {
  const env = /^ {6}JARVIS_PW_WORKERS: "4"$/m;
  assert.match(APP_JOBS.get("ui"), env, "the ui job's env, where `npm --prefix ui run e2e` runs");
  assert.ok(!/JARVIS_PW_WORKERS/.test(APP_JOBS.get("rust")), "the rust job runs the gateway config, which keeps one worker");
  const config = readFileSync(join(ROOT, "ui", "playwright.config.ts"), "utf8");
  // Run the config's own expression (types stripped) against environments, not its text.
  const body = /function workerCount\([^)]*\)[^{]*\{\s*return ([^;]+);/.exec(config)?.[1];
  const line = /^\s+workers: (.+),$/m.exec(config)?.[1];
  assert.ok(body && line, "workerCount and the workers line are found");
  const workerCount = new Function("text", `return ${body};`);
  const workers = new Function("workerCount", "env", `return ${line.replace(/process\.env/g, "env")};`);
  const of = (env) => workers(workerCount, env);
  assert.equal(of({ JARVIS_PW_WORKERS: "4", CI: "true" }), 4);
  assert.equal(of({ JARVIS_PW_WORKERS: "2", CI: "true" }), 2);
  for (const bad of ["", "0", "-1", "2.5", "4x", " 4", "NaN", "1e3"]) {
    assert.equal(of({ JARVIS_PW_WORKERS: bad, CI: "true" }), 2, `${JSON.stringify(bad)} is no worker count: two in CI`);
    assert.equal(of({ JARVIS_PW_WORKERS: bad }), undefined, `${JSON.stringify(bad)} is no worker count: the default locally`);
  }
  assert.equal(of({ CI: "true" }), 2, "unset: two in CI");
  assert.equal(of({}), undefined, "unset: the default on a developer's machine");
  assert.match(readFileSync(join(ROOT, "ui", "playwright.gateway.config.ts"), "utf8"), /workers: 1,/, "the gateway run stays one worker: a pairing is shared state");
});

// A real failure re-run by a machine would hide it and spend the run's 50 re-runs.
test("retry_runner_re_runs_only_a_job_that_never_got_a_runner_and_stops_at_its_cap", () => {
  const retry = WORKFLOWS.find((workflow) => workflow.name === "retry-runner.yml")?.text;
  assert.ok(retry, "retry-runner.yml");
  assert.match(retry, /^ {4}workflows: \[app, release\]$/m);
  assert.match(retry, /if: github\.event\.workflow_run\.conclusion == 'failure'/);
  assert.match(retry, /\(\.steps \| length\) == 0 and \(\.runner_name \/\/ ""\) == ""/);
  assert.match(retry, /if \[ "\$other" -gt 0 \] \|\| \[ "\$unacquired" -eq 0 \]; then/);
  assert.match(retry, /MAX_ATTEMPTS: \d+/);
  assert.match(retry, /gh run rerun "\$RUN_ID" --failed/);
});
