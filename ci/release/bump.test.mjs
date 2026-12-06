// A real bare repository: the fast-forward refusal is git's own, and a fake would only assume it.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { appRun, plan, pushAuth, release } from "./bump.mjs";

const REPO = "owner/app";
const IDENTITY = ["-c", "user.name=test", "-c", "user.email=test@example.invalid"];

const folders = [];
after(() => folders.forEach((folder) => rmSync(folder, { recursive: true, force: true })));

function git(dir, ...args) {
  return execFileSync("git", ["-C", dir, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

function repository(version = "0.1.0") {
  const top = mkdtempSync(join(tmpdir(), "release-bump-"));
  folders.push(top);
  const origin = join(top, "origin.git");
  const work = join(top, "work");
  execFileSync("git", ["init", "-q", "--bare", "-b", "main", origin]);
  execFileSync("git", ["init", "-q", "-b", "main", work]);
  mkdirSync(join(work, "shell"));
  writeFileSync(join(work, "shell", "tauri.conf.json"), `{\n  "productName": "app",\n  "version": "${version}"\n}\n`);
  writeFileSync(join(work, "shell", "Cargo.toml"), `[package]\nname = "jarvis-shell"\nversion = "${version}"\n\n[dependencies]\n`);
  writeFileSync(join(work, "Cargo.lock"), `[[package]]\nname = "jarvis-engine"\nversion = "${version}"\n\n[[package]]\nname = "jarvis-shell"\nversion = "${version}"\n`);
  writeFileSync(join(work, "README.md"), "app\n");
  git(work, "add", ".");
  git(work, ...IDENTITY, "commit", "-q", "-m", "first");
  git(work, "remote", "add", "origin", origin);
  git(work, "push", "-q", "origin", "main");
  return { top, origin, work, sha: git(work, "rev-parse", "HEAD") };
}

function moveMain({ top, origin }) {
  const other = join(top, "other");
  execFileSync("git", ["clone", "-q", origin, other]);
  writeFileSync(join(other, "README.md"), "app, changed\n");
  git(other, ...IDENTITY, "commit", "-q", "-am", "another change");
  git(other, "push", "-q", "origin", "main");
  return git(other, "rev-parse", "HEAD");
}

const green = (sha) => ({ workflow_runs: [{ head_sha: sha, status: "completed", conclusion: "success", html_url: "https://example.invalid/run/1" }] });

function fakeGh({ origin, main, tags = [], tagAt = {}, releases = {}, runs, runsFail } = {}) {
  const calls = [];
  const gh = (args) => {
    calls.push(args);
    const path = args[1] ?? "";
    if (args[0] === "release" && path === "view") {
      const draft = releases[args[2]];
      return draft === undefined ? { status: 1, stdout: "", stderr: "release not found\n" } : { status: 0, stdout: `${draft}\n`, stderr: "" };
    }
    const commit = /^repos\/owner\/app\/commits\/(.+)$/.exec(path);
    if (commit) return { status: 0, stdout: `${tagAt[commit[1]] ?? "c".repeat(40)}\n`, stderr: "" };
    if (path === `repos/${REPO}/git/ref/heads/main`) {
      return { status: 0, stdout: `${main ?? git(origin, "rev-parse", "main")}\n`, stderr: "" };
    }
    const tag = /^repos\/owner\/app\/git\/ref\/tags\/(.+)$/.exec(path);
    if (tag) return tags.includes(tag[1]) ? { status: 0, stdout: "{}", stderr: "" } : { status: 1, stdout: "", stderr: "gh: Not Found (HTTP 404)\n" };
    if (path.startsWith(`repos/${REPO}/actions/workflows/app.yml/runs?`)) {
      if (runsFail) return { status: 1, stdout: "", stderr: "gh: Server Error (HTTP 500)\n" };
      return { status: 0, stdout: JSON.stringify(runs), stderr: "" };
    }
    throw new Error(`the fake gh has no answer for ${args.join(" ")}`);
  };
  return { gh, calls };
}

const dispatch = (fields) => ({ repo: REPO, event: "workflow_dispatch", ref: "refs/heads/main", bump: "minor", version: "", skipAppCheck: false, ...fields });

test("plan: a tag push builds its tag's commit, whatever the inputs", () => {
  assert.deepEqual(plan({ event: "push", ref: "refs/tags/v0.2.0", bump: "", version: "" }), { kind: "tag" });
});

test("plan: a dispatch bumps, or keeps the committed version with none", () => {
  const main = { event: "workflow_dispatch", ref: "refs/heads/main" };
  for (const bump of ["patch", "minor", "major"]) assert.deepEqual(plan({ ...main, bump, version: "" }), { kind: "bump", bump, version: "" });
  assert.deepEqual(plan({ ...main, bump: "none", version: "" }), { kind: "keep" });
  assert.deepEqual(plan({ ...main, bump: "patch", version: " 1.0.0 " }), { kind: "bump", bump: "patch", version: "1.0.0" }, "an exact version wins over the bump");
});

test("plan: refuses a dispatch from another branch, an unknown bump, a bad version, and none with a version", () => {
  const main = { event: "workflow_dispatch", ref: "refs/heads/main", version: "" };
  assert.throws(() => plan({ ...main, ref: "refs/heads/feat/x", bump: "minor" }), /from main only, not refs\/heads\/feat\/x/);
  assert.throws(() => plan({ ...main, bump: "build" }), /patch, minor, major or none/);
  for (const version of ["1.2", "v1.2.0", "1.2.0-rc.1"]) assert.throws(() => plan({ ...main, bump: "minor", version }), /x\.y\.z/, version);
  assert.throws(() => plan({ ...main, bump: "none", version: "1.0.0" }), /none releases the committed version/);
  assert.throws(() => plan({ event: "schedule", ref: "refs/heads/main", bump: "", version: "" }), /schedule/);
});

test("appRun: the newest app run on main must have finished green", () => {
  const sha = "a".repeat(40);
  assert.deepEqual(appRun(REPO, sha, fakeGh({ runs: green(sha) }).gh).problems, []);
  const older = appRun(REPO, sha, fakeGh({ runs: green("b".repeat(40)) }).gh);
  assert.deepEqual(older.problems, [], "a later commit with no app run (documentation, a version commit) is no problem");
  assert.match(older.note, /bbbbbbbbbbbb/);
  const running = appRun(REPO, sha, fakeGh({ runs: { workflow_runs: [{ head_sha: sha, status: "in_progress", conclusion: null, html_url: "u" }] } }).gh);
  assert.match(running.problems.join("\n"), /has not finished/);
  const red = appRun(REPO, sha, fakeGh({ runs: { workflow_runs: [{ head_sha: sha, status: "completed", conclusion: "failure", html_url: "u" }] } }).gh);
  assert.match(red.problems.join("\n"), /ended failure/);
  assert.match(appRun(REPO, sha, fakeGh({ runs: { workflow_runs: [] } }).gh).problems.join("\n"), /no app run/);
  assert.match(appRun(REPO, sha, fakeGh({ runsFail: true }).gh).problems.join("\n"), /HTTP 500/, "a read that fails is a refusal");
});

test("a tag push builds GITHUB_SHA and reads nothing", () => {
  const { origin, work, sha } = repository();
  const { gh, calls } = fakeGh({ origin });
  assert.deepEqual(release({ repo: REPO, sha, event: "push", ref: "refs/tags/v0.1.0", bump: "", version: "", skipAppCheck: false }, { gh, root: work }), { sha, version: "0.1.0" });
  assert.deepEqual(calls, []);
  assert.equal(git(origin, "rev-parse", "main"), sha);
});

test("a dispatch with none releases main's HEAD as it is, after the app run check", () => {
  const { origin, work, sha } = repository();
  const { gh, calls } = fakeGh({ origin, tags: ["v0.1.0"], runs: green(sha) });
  assert.deepEqual(release({ ...dispatch({ bump: "none" }), sha }, { gh, root: work }), { sha, version: "0.1.0" }, "the /release skill reads the version from the job's log");
  assert.ok(calls.some((call) => call[1].includes("actions/workflows/app.yml/runs")));
  assert.equal(git(origin, "rev-parse", "main"), sha, "nothing pushed");
});

test("a dispatch bumps, commits the three files as the bot and pushes a fast-forward to main", () => {
  const { origin, work, sha } = repository();
  const { gh } = fakeGh({ origin, tags: ["v0.1.0"], runs: green(sha) });
  const out = release({ ...dispatch({ bump: "minor" }), sha }, { gh, root: work });
  assert.equal(out.version, "0.2.0");
  assert.equal(git(origin, "rev-parse", "main"), out.sha, "main is the bump commit");
  assert.equal(git(origin, "rev-parse", "main^"), sha, "whose parent is the run's commit");
  assert.equal(git(origin, "log", "-1", "--format=%s", "main"), "App version 0.2.0");
  assert.equal(git(origin, "log", "-1", "--format=%an <%ae>|%cn", "main"), "github-actions[bot] <41898282+github-actions[bot]@users.noreply.github.com>|github-actions[bot]");
  assert.deepEqual(git(origin, "diff", "--name-only", sha, "main").split("\n"), ["Cargo.lock", "shell/Cargo.toml", "shell/tauri.conf.json"]);
  assert.match(git(origin, "show", "main:Cargo.lock"), /name = "jarvis-engine"\nversion = "0\.1\.0"/, "the engine's version is never touched");
});

test("an exact version is bumped to as given", () => {
  const { origin, work, sha } = repository();
  const { gh } = fakeGh({ origin, tags: ["v0.1.0"], runs: green(sha) });
  assert.equal(release({ ...dispatch({ bump: "patch", version: "0.4.0" }), sha }, { gh, root: work }).version, "0.4.0");
  assert.match(git(origin, "show", "main:shell/tauri.conf.json"), /"version": "0\.4\.0"/);
});

test("main moved since the run started: refused before any write, never rebased", () => {
  const repo = repository();
  const moved = moveMain(repo);
  const { gh } = fakeGh({ origin: repo.origin, tags: ["v0.1.0"], runs: green(repo.sha) });
  assert.throws(() => release({ ...dispatch(), sha: repo.sha }, { gh, root: repo.work }), new RegExp(`main moved from ${repo.sha} to ${moved}`));
  assert.equal(git(repo.origin, "rev-parse", "main"), moved);
  assert.equal(git(repo.work, "status", "--porcelain"), "", "the checkout is left as it was");
});

test("main moved after the check: the push is refused as no fast-forward, and main keeps the other commit", () => {
  const repo = repository();
  const moved = moveMain(repo);
  const { gh } = fakeGh({ origin: repo.origin, main: repo.sha, tags: ["v0.1.0"], runs: green(repo.sha) });
  // The last line of git's stderr is a hint; a rule's or an auth refusal is on an earlier line.
  assert.throws(() => release({ ...dispatch(), sha: repo.sha }, { gh, root: repo.work }), /push to main was refused[\s\S]*\[rejected\][\s\S]*failed to push some refs/);
  assert.equal(git(repo.origin, "rev-parse", "main"), moved);
});

test("a committed version that was never tagged is released with none, not skipped", () => {
  const { origin, work, sha } = repository();
  const { gh } = fakeGh({ origin, tags: [], runs: green(sha) });
  assert.throws(() => release({ ...dispatch(), sha }, { gh, root: work }), /v0\.1\.0 has no tag.*bump none/);
  assert.equal(git(origin, "rev-parse", "main"), sha);
});

// A run that bumped and tagged main's HEAD, then failed before the publish: a second dispatch with
// a bump would leave that tag and its draft behind and skip the version. Its own run's "re-run
// failed jobs", or `none`, finishes it. A tag on an older commit (a fix landed since) is spent.
test("a committed version tagged on main's HEAD and not published refuses a bump, naming what is left", () => {
  const { origin, work, sha } = repository();
  for (const [releases, left] of [[{ "v0.1.0": "true" }, /the draft release v0\.1\.0 is left/], [{}, /no release v0\.1\.0 was made/]]) {
    const { gh } = fakeGh({ origin, tags: ["v0.1.0"], tagAt: { "v0.1.0": sha }, releases, runs: green(sha) });
    assert.throws(() => release({ ...dispatch(), sha }, { gh, root: work }), /v0\.1\.0 is tagged on main's HEAD and not published.*"re-run failed jobs" of that run still finishes v0\.1\.0.*bump none/is);
    assert.throws(() => release({ ...dispatch(), sha }, { gh, root: work }), left);
    assert.equal(git(origin, "rev-parse", "main"), sha);
  }
});

// Two dispatches in an hour: the second waits in the concurrency group, then finds the first one's
// release published on HEAD. A bump would ship the same code under a new, final version that every
// installed app updates to. An exact version is the deliberate way to do it anyway.
test("a bump with nothing new since the published release on main's HEAD is refused, unless an exact version is given", () => {
  const { origin, work, sha } = repository();
  const published = { origin, tags: ["v0.1.0"], tagAt: { "v0.1.0": sha }, releases: { "v0.1.0": "false" }, runs: green(sha) };
  assert.throws(() => release({ ...dispatch(), sha }, { gh: fakeGh(published).gh, root: work }), /nothing new since v0\.1\.0.*exact version/s);
  assert.equal(git(origin, "rev-parse", "main"), sha);
  assert.equal(release({ ...dispatch({ version: "0.1.1" }), sha }, { gh: fakeGh(published).gh, root: work }).version, "0.1.1");
});

test("a committed version tagged on an older commit is spent: the bump goes on", () => {
  const { origin, work, sha } = repository();
  const { gh } = fakeGh({ origin, tags: ["v0.1.0"], tagAt: { "v0.1.0": "d".repeat(40) }, releases: { "v0.1.0": "true" }, runs: green(sha) });
  assert.equal(release({ ...dispatch(), sha }, { gh, root: work }).version, "0.2.0");
});

test("pushAuth is the header actions/checkout writes, for github.com only, and nothing without a token", () => {
  assert.deepEqual(pushAuth("t0ken"), {
    GIT_CONFIG_COUNT: "1",
    GIT_CONFIG_KEY_0: "http.https://github.com/.extraheader",
    GIT_CONFIG_VALUE_0: `AUTHORIZATION: basic ${Buffer.from("x-access-token:t0ken").toString("base64")}`,
  });
  assert.deepEqual(pushAuth(""), {});
  assert.deepEqual(pushAuth(undefined), {});
});

// The token must reach the push and no other git child (a commit hook would read it otherwise).
test("the push env reaches the git push only", { skip: process.platform === "win32" }, () => {
  const { top, origin, work, sha } = repository();
  const hooks = join(top, "hooks");
  mkdirSync(hooks);
  for (const hook of ["pre-commit", "pre-push"]) {
    writeFileSync(join(hooks, hook), `#!/bin/sh\ntouch "${join(top, hook)}.ran"\n`);
    chmodSync(join(hooks, hook), 0o755);
  }
  const pushEnv = { GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "core.hooksPath", GIT_CONFIG_VALUE_0: hooks };
  const { gh } = fakeGh({ origin, tags: ["v0.1.0"], runs: green(sha) });
  release({ ...dispatch(), sha }, { gh, root: work, pushEnv });
  assert.ok(existsSync(join(top, "pre-push.ran")), "the push got the env");
  assert.ok(!existsSync(join(top, "pre-commit.ran")), "the commit did not");
});

test("a version whose tag exists is refused: a tag is final", () => {
  const { origin, work, sha } = repository();
  const { gh } = fakeGh({ origin, tags: ["v0.1.0", "v0.2.0"], runs: green(sha) });
  assert.throws(() => release({ ...dispatch(), sha }, { gh, root: work }), /v0\.2\.0 exists/);
  assert.equal(git(origin, "rev-parse", "main"), sha);
});

test("a red app run stops the bump unless the check is skipped", () => {
  const { origin, work, sha } = repository();
  const red = { workflow_runs: [{ head_sha: sha, status: "completed", conclusion: "failure", html_url: "u" }] };
  assert.throws(() => release({ ...dispatch(), sha }, { gh: fakeGh({ origin, tags: ["v0.1.0"], runs: red }).gh, root: work }), /ended failure.*skip_app_check/s);
  assert.equal(git(origin, "rev-parse", "main"), sha);
  const { gh, calls } = fakeGh({ origin, tags: ["v0.1.0"], runs: red });
  assert.equal(release({ ...dispatch({ skipAppCheck: true }), sha }, { gh, root: work }).version, "0.2.0");
  assert.ok(!calls.some((call) => call[1].includes("actions/workflows")), "a skipped check reads no run");
});

test("the files are read from the checkout, which must be the run's commit", () => {
  const { origin, work, sha } = repository();
  writeFileSync(join(work, "README.md"), "dirty\n");
  git(work, ...IDENTITY, "commit", "-q", "-am", "a local commit");
  const { gh } = fakeGh({ origin, tags: ["v0.1.0"], runs: green(sha) });
  assert.throws(() => release({ ...dispatch(), sha }, { gh, root: work }), /checkout is at/);
  assert.equal(readFileSync(join(work, "shell", "tauri.conf.json"), "utf8").includes('"0.1.0"'), true);
});
