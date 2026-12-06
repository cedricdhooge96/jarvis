// The guard every release-path upload and the publish run first: the tag still names this run's
// commit, and the release is still a draft. Else a re-run of an older run, or of one job of a
// published release, would mix two commits' files or replace an asset `latest.json` points at.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { draftProblems } from "./draft-guard.mjs";

const SHA = "a".repeat(40);
const OTHER = "b".repeat(40);
const RUN = { repo: "owner/app", tag: "v0.2.0", sha: SHA };

/** A fake `gh`: the tag's commit and the release's draft flag, each an answer or a failure. */
function fakeGh({ commit = { stdout: `${SHA}\n` }, draft = { stdout: "true\n" } } = {}) {
  const calls = [];
  const gh = (args) => {
    calls.push(args);
    const answer = args[0] === "api" ? commit : draft;
    return { status: answer.status ?? 0, stdout: answer.stdout ?? "", stderr: answer.stderr ?? "" };
  };
  return { gh, calls };
}

test("a draft whose tag names this run's commit passes", () => {
  const { gh, calls } = fakeGh();
  assert.deepEqual(draftProblems(RUN, gh), []);
  assert.deepEqual(calls, [
    ["api", "repos/owner/app/commits/v0.2.0", "--jq", ".sha"],
    ["release", "view", "v0.2.0", "--json", "isDraft", "--jq", ".isDraft"],
  ]);
});

test("a tag moved to another commit is refused, naming both", () => {
  const { gh } = fakeGh({ commit: { stdout: `${OTHER}\n` } });
  const [problem, ...rest] = draftProblems(RUN, gh);
  assert.match(problem, new RegExp(`v0\\.2\\.0 is at ${OTHER}.*${SHA}`));
  assert.deepEqual(rest, []);
});

test("a published release is refused", () => {
  const { gh } = fakeGh({ draft: { stdout: "false\n" } });
  assert.deepEqual(draftProblems(RUN, gh).length, 1);
  assert.match(draftProblems(RUN, gh)[0], /v0\.2\.0 is published/);
});

test("a read that fails is refused with its last line, never read as a pass", () => {
  const { gh } = fakeGh({
    commit: { status: 1, stderr: "detail\ngh: Not Found (HTTP 404)\n" },
    draft: { status: 1, stderr: "release not found\n" },
  });
  const problems = draftProblems(RUN, gh);
  assert.equal(problems.length, 2);
  assert.match(problems[0], /HTTP 404/);
  assert.match(problems[1], /release not found/);
});

// prepare's check before it deletes an earlier run's draft: there may be no draft yet, so only
// the tag's commit is read, and a moved tag stops a re-run before it deletes a newer run's draft.
test("tagOnly reads only the tag's commit", () => {
  const { gh, calls } = fakeGh({ draft: { status: 1, stderr: "release not found\n" } });
  assert.deepEqual(draftProblems(RUN, gh, { tagOnly: true }), []);
  assert.deepEqual(calls, [["api", "repos/owner/app/commits/v0.2.0", "--jq", ".sha"]]);
  const moved = fakeGh({ commit: { stdout: `${OTHER}\n` } });
  assert.match(draftProblems(RUN, moved.gh, { tagOnly: true }).join("\n"), /is at/);
});

test("a missing tag, commit or repository is refused before any call", () => {
  for (const missing of ["repo", "tag", "sha"]) {
    const { gh, calls } = fakeGh();
    assert.throws(() => draftProblems({ ...RUN, [missing]: "" }, gh), new RegExp(missing === "sha" ? "RELEASE_SHA" : missing === "repo" ? "GH_REPO" : "tag"));
    assert.deepEqual(calls, []);
  }
});

// A dispatch builds the commit its `bump` job pushed, not the run's GITHUB_SHA (the commit before
// the bump). A job whose checkout missed that commit would build the old version under the new
// tag, so the guard compares the checkout's HEAD too, and an unread HEAD is a refusal.
test("a checkout at another commit than the release's is refused, naming both", () => {
  const { gh } = fakeGh();
  assert.deepEqual(draftProblems({ ...RUN, head: SHA }, gh), []);
  const [problem, ...rest] = draftProblems({ ...RUN, head: OTHER }, gh);
  assert.match(problem, new RegExp(`checkout is at ${OTHER}.*${SHA}`));
  assert.deepEqual(rest, []);
  assert.match(draftProblems({ ...RUN, head: "" }, gh, { tagOnly: true }).join("\n"), /could not read the checkout's commit/);
});

const scratch = mkdtempSync(join(tmpdir(), "draft-guard-"));
after(() => rmSync(scratch, { recursive: true, force: true }));

// A stub `gh` answering the tag's commit with $GH_STUB_SHA and the draft flag with $GH_STUB_DRAFT.
const STUB_GH = `#!/usr/bin/env node
const argv = process.argv.slice(2);
process.stdout.write((argv[0] === "api" ? process.env.GH_STUB_SHA : process.env.GH_STUB_DRAFT) + "\\n");
`;

/** A git checkout in the scratch folder with one commit: the guard's cwd, its HEAD the release's commit. */
function checkout() {
  const dir = join(scratch, "checkout");
  const git = (...args) => execFileSync("git", ["-C", dir, ...args], { encoding: "utf8" }).trim();
  execFileSync("git", ["init", "-q", dir]);
  git("-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-q", "--allow-empty", "-m", "the release");
  return { dir, head: git("rev-parse", "HEAD") };
}

test("the command exits 0 on a pass and 1 with each problem on stderr", { skip: process.platform === "win32" }, () => {
  const gh = join(scratch, "gh");
  writeFileSync(gh, STUB_GH);
  chmodSync(gh, 0o755);
  const script = join(dirname(fileURLToPath(import.meta.url)), "draft-guard.mjs");
  const { dir, head } = checkout();
  const env = (sha, draft) => ({ ...process.env, PATH: `${scratch}${delimiter}${process.env.PATH}`, GH_REPO: "owner/app", RELEASE_SHA: head, GH_STUB_SHA: sha, GH_STUB_DRAFT: draft });
  const guard = (args, environment) => spawnSync(process.execPath, [script, ...args], { encoding: "utf8", cwd: dir, env: environment });

  const pass = guard(["v0.2.0"], env(head, "true"));
  assert.equal(pass.status, 0, pass.stderr);

  const fail = guard(["v0.2.0"], env(OTHER, "false"));
  assert.equal(fail.status, 1);
  assert.match(fail.stderr, /is at/);
  assert.match(fail.stderr, /is published/);

  const tagOnly = guard(["--tag-only", "v0.2.0"], env(head, "false"));
  assert.equal(tagOnly.status, 0, tagOnly.stderr);
  const moved = guard(["--tag-only", "v0.2.0"], env(OTHER, "true"));
  assert.equal(moved.status, 1);
  assert.match(moved.stderr, /is at/);

  // GITHUB_SHA is the commit before a dispatch's bump: the guard never falls back to it.
  const { RELEASE_SHA: _unset, ...noRelease } = env(head, "true");
  const unset = guard(["v0.2.0"], { ...noRelease, GITHUB_SHA: head });
  assert.equal(unset.status, 1);
  assert.match(unset.stderr, /RELEASE_SHA/);

  // A checkout at another commit than RELEASE_SHA: the job built the wrong commit.
  const elsewhere = guard(["v0.2.0"], { ...env(SHA, "true"), RELEASE_SHA: SHA });
  assert.equal(elsewhere.status, 1);
  assert.match(elsewhere.stderr, /checkout is at/);
});
