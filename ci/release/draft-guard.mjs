// The guard before every write to a release (release.yml's uploads and its publish, helpers.yml's
// upload to a `v*` release):
//
//   GH_REPO=<owner/name> RELEASE_SHA=<sha> node ci/release/draft-guard.mjs [--tag-only] <tag>
//
// `--tag-only` checks the tag's commit alone (prepare, before it deletes an earlier draft).
//
// `RELEASE_SHA` is the commit the release builds: release.yml's `bump` job's output, the commit it
// pushed to main on a dispatch, the tag's commit on a tag push. Never `GITHUB_SHA`, which on a
// dispatch is the commit before the bump: the guard refuses when `RELEASE_SHA` is not set.
//
// Exit 0 when the tag still names this run's commit, the checkout it runs in (its cwd) is that
// commit, and the release is still a draft; else 1, each reason on stderr. Without it, a "re-run
// failed jobs" of an older run after the tag moved would add its commit's files to the newer run's
// draft, a job whose checkout missed the bump would upload the old version's build under the new
// tag, and a re-run of one job of a published release would replace an asset (a new id) that
// `latest.json` points at. A read that fails is a refusal, never a pass. It reads with `gh` (an
// authenticated one, as every release job has) and `git rev-parse HEAD`.
import { spawnSync } from "node:child_process";
import { realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

const lastLine = (text) => text.trim().split("\n").at(-1) ?? "";

/**
 * The reasons the release `tag` may not be written by the run of `sha`, none when it may.
 * `gh(args)` runs `gh` and returns `{status, stdout, stderr}`. With `tagOnly` only the tag's
 * commit is read: prepare's check before it deletes an earlier run's draft, when none may exist.
 * `head`, when given, is the checkout's commit ("" when it could not be read): it must be `sha`.
 */
export function draftProblems({ repo, tag, sha, head }, gh, { tagOnly = false } = {}) {
  if (!repo) throw new Error("no repository: set GH_REPO");
  if (!tag) throw new Error("no tag: usage: node ci/release/draft-guard.mjs <tag>");
  if (!sha) throw new Error("no commit: set RELEASE_SHA (release.yml's bump output)");
  const problems = [];

  if (head !== undefined && head !== sha) {
    problems.push(head ? `the checkout is at ${head}, and the release is ${sha}: this job built another commit` : "could not read the checkout's commit (git rev-parse HEAD)");
  }

  const commit = gh(["api", `repos/${repo}/commits/${tag}`, "--jq", ".sha"]);
  if (commit.status !== 0) {
    problems.push(`could not read the tag ${tag}'s commit: ${lastLine(commit.stderr)}`);
  } else if (commit.stdout.trim() !== sha) {
    problems.push(`the tag ${tag} is at ${commit.stdout.trim()}, and this run built ${sha}: start a new run for the tag`);
  }
  if (tagOnly) return problems;

  const draft = gh(["release", "view", tag, "--json", "isDraft", "--jq", ".isDraft"]);
  if (draft.status !== 0) {
    problems.push(`could not read the release ${tag}: ${lastLine(draft.stderr)}`);
  } else if (draft.stdout.trim() !== "true") {
    problems.push(`the release ${tag} is published: its assets are not replaced (release a new version)`);
  }
  return problems;
}

function main(args) {
  const tagOnly = args[0] === "--tag-only";
  const [tag, ...extra] = tagOnly ? args.slice(1) : args;
  if (extra.length > 0) {
    console.error("usage: node ci/release/draft-guard.mjs [--tag-only] <tag>");
    return 2;
  }
  const gh = (args) => {
    const run = spawnSync("gh", args, { encoding: "utf8" });
    if (run.error) return { status: 1, stdout: "", stderr: run.error.message };
    return { status: run.status, stdout: run.stdout, stderr: run.stderr };
  };
  const sha = process.env.RELEASE_SHA;
  const rev = spawnSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" });
  const head = rev.status === 0 ? rev.stdout.trim() : "";
  const problems = draftProblems({ repo: process.env.GH_REPO, tag, sha, head }, gh, { tagOnly });
  if (problems.length > 0) {
    for (const problem of problems) console.error(`::error::${problem}`);
    return 1;
  }
  console.log(tagOnly ? `${tag} is at ${sha}` : `${tag} is a draft at ${sha}`);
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
    console.error(`draft-guard: ${error.message}`);
    process.exitCode = 1;
  }
}
