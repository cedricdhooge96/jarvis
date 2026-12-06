// release.yml's `bump` job: the commit the release builds, written to `$GITHUB_OUTPUT` as `sha`
// (and `version`, the new version when it bumped):
//
//   GH_REPO=<owner/name> BUMP=<patch|minor|major|none> VERSION=<x.y.z or empty> \
//     SKIP_APP_CHECK=<true|false> node ci/release/bump.mjs
//
// It reads GitHub's own `GITHUB_EVENT_NAME`, `GITHUB_REF` and `GITHUB_SHA`, and runs in the job's
// checkout of `GITHUB_SHA`.
//
// - A tag push (`v*`, by hand) builds the tag's commit, `GITHUB_SHA`, as before: no read, no write.
// - A dispatch runs from main only. Unless `SKIP_APP_CHECK` is `true`, main's newest `app` run
//   must have finished green (`appRun`). Then:
//   - `none` builds `GITHUB_SHA` with the committed version, as it is: the retry of a release whose
//     version commit is on main already.
//   - `patch`, `minor`, `major`, or an exact `VERSION` (which wins over the bump): main's HEAD
//     must still be `GITHUB_SHA`, the committed version must have its tag (else it was never
//     released, and a bump would skip it: `none` releases it), that tag must be published or on
//     an older commit (a tag on HEAD with a draft is an earlier run that failed after its tag:
//     its "re-run failed jobs", or `none`, finishes it), and the new version's tag must not exist
//     (a tag is final). Only then are the three files bumped (`scripts/version.mjs`),
//     committed as "App version <x.y.z>" by github-actions[bot], and pushed to main with no force:
//     a main that moved refuses the push, and nothing is rebased.
//
// Every check is a read that fails closed: a read that fails is a refusal, never a pass. Exit 0
// with the outputs written, else 1 with the reason on stderr (`::error::`). It reads with `gh`
// (authenticated by `GH_TOKEN`) and pushes with `git push origin`, whose credentials the job
// gives through git's environment configuration, never `.git/config`.
import { appendFileSync, realpathSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { bump as bumpFiles, check, next, versions } from "../../scripts/version.mjs";

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const BUMPS = ["patch", "minor", "major"];
const FILES = ["shell/tauri.conf.json", "shell/Cargo.toml", "Cargo.lock"];
const BOT = { name: "github-actions[bot]", email: "41898282+github-actions[bot]@users.noreply.github.com" };

const lastLine = (text) => text.trim().split("\n").at(-1) ?? "";
const short = (sha) => sha.slice(0, 12);

/**
 * What a run does, from its event and inputs: `tag` (a tag push builds its commit), `keep` (a
 * dispatch releases the committed version as it is) or `bump` (with the bump, or the exact
 * version that wins over it). Throws a refusal.
 */
export function plan({ event, ref, bump, version }) {
  if (event === "push") return { kind: "tag" };
  if (event !== "workflow_dispatch") throw new Error(`a release runs on a v* tag push or a dispatch, not on ${event}`);
  if (ref !== "refs/heads/main") throw new Error(`a release dispatch runs from main only, not ${ref} (or push a v* tag by hand)`);
  const exact = (version ?? "").trim();
  if (bump === "none") {
    if (exact) throw new Error(`bump none releases the committed version as it is: leave version empty (${exact}), or pick a bump`);
    return { kind: "keep" };
  }
  if (!BUMPS.includes(bump)) throw new Error(`the bump ${JSON.stringify(bump)} is not patch, minor, major or none`);
  if (exact && !SEMVER.test(exact)) throw new Error(`the version ${JSON.stringify(exact)} is not x.y.z`);
  return { kind: "bump", bump, version: exact };
}

/**
 * Main's newest `app` run on a push: it must have finished green. It may be on an older commit
 * than `sha`: a push of only documentation starts no app run (`paths-ignore`), nor does a version
 * commit this workflow pushed (a push with `GITHUB_TOKEN` starts no run); `note` says so.
 */
export function appRun(repo, sha, gh) {
  const read = gh(["api", `repos/${repo}/actions/workflows/app.yml/runs?branch=main&event=push&per_page=1`]);
  if (read.status !== 0) return { problems: [`could not read main's app runs: ${lastLine(read.stderr)}`], note: "" };
  let run;
  try {
    run = JSON.parse(read.stdout).workflow_runs?.[0];
  } catch (error) {
    return { problems: [`could not read main's app runs: ${error.message}`], note: "" };
  }
  if (!run) return { problems: ["main has no app run on a push"], note: "" };
  const on = `main's newest app run, on ${short(run.head_sha)} (${run.html_url}),`;
  if (run.status !== "completed") return { problems: [`${on} has not finished: wait for it`], note: "" };
  if (run.conclusion !== "success") return { problems: [`${on} ended ${run.conclusion}`], note: "" };
  const note = run.head_sha === sha ? `${on} passed` : `${on} passed; the commits after it up to ${short(sha)} started no app run (documentation only, or a version commit)`;
  return { problems: [], note };
}

/** Whether `tag` exists: a 404 is no; any other failure is a refusal. */
function tagExists(repo, tag, gh) {
  const read = gh(["api", `repos/${repo}/git/ref/tags/${tag}`]);
  if (read.status === 0) return true;
  if (/HTTP 404/.test(read.stderr)) return false;
  throw new Error(`could not read the tag ${tag}: ${lastLine(read.stderr)}`);
}

/**
 * Whether the existing `tag` is spent for a bump: on another commit than `sha` (a fix landed since,
 * and the tag is final), or published. A tag on `sha` itself whose release is a draft or missing
 * is an earlier run that failed after its tag: a bump would skip its version. A read that fails
 * is a refusal.
 */
function published(repo, tag, sha, gh) {
  const at = gh(["api", `repos/${repo}/commits/${tag}`, "--jq", ".sha"]);
  if (at.status !== 0) throw new Error(`could not read the tag ${tag}'s commit: ${lastLine(at.stderr)}`);
  if (at.stdout.trim() !== sha) return true;
  const draft = gh(["release", "view", tag, "--json", "isDraft", "--jq", ".isDraft"]);
  if (draft.status === 0) return draft.stdout.trim() === "false";
  if (lastLine(draft.stderr) === "release not found") return false;
  throw new Error(`could not read the release ${tag}: ${lastLine(draft.stderr)}`);
}

/** The one version the three files say; a refusal when they disagree. */
function committed(root) {
  const found = versions(root);
  if (found.some(({ version }) => version !== found[0].version)) {
    throw new Error(`the three files say different versions: ${found.map(({ name, version }) => `${name}: ${version}`).join(", ")}`);
  }
  return found[0].version;
}

function gitIn(root) {
  return (args, env = {}) => {
    const run = spawnSync("git", ["-C", root, ...args], { encoding: "utf8", env: { ...process.env, ...env } });
    if (run.error) return { status: 1, stdout: "", stderr: run.error.message };
    return { status: run.status, stdout: run.stdout, stderr: run.stderr };
  };
}

/**
 * The commit this run releases, `{sha, version}` (`version` empty when it bumped nothing). On a
 * bump it writes, commits and pushes; every check comes before the first write. `gh(args)` runs
 * `gh` and returns `{status, stdout, stderr}`; `root` is the job's checkout.
 */
export function release({ repo, sha, event, ref, bump, version, skipAppCheck }, { gh, root, log = () => {} }) {
  if (!repo) throw new Error("no repository: set GH_REPO");
  if (!sha) throw new Error("no commit: GITHUB_SHA is not set");
  const what = plan({ event, ref, bump, version });
  if (what.kind === "tag") return { sha, version: "" };

  if (skipAppCheck) {
    log("the app run check is skipped (skip_app_check)");
  } else {
    const { problems, note } = appRun(repo, sha, gh);
    if (problems.length > 0) throw new Error(`${problems.join("; ")}: fix main, or dispatch with skip_app_check to release anyway`);
    log(note);
  }
  if (what.kind === "keep") return { sha, version: "" };

  const git = gitIn(root);
  const main = gh(["api", `repos/${repo}/git/ref/heads/main`, "--jq", ".object.sha"]);
  if (main.status !== 0) throw new Error(`could not read main's HEAD: ${lastLine(main.stderr)}`);
  const head = main.stdout.trim();
  if (head !== sha) {
    throw new Error(`main moved from ${sha} to ${head} since this run started: dispatch again (it bumps from the new HEAD), or with bump none if ${short(head)} is this release's version commit`);
  }
  const local = git(["rev-parse", "HEAD"]);
  if (local.status !== 0 || local.stdout.trim() !== sha) throw new Error(`the checkout is at ${local.stdout.trim() || "an unread commit"}, the run's commit is ${sha}`);

  const current = committed(root);
  if (!tagExists(repo, `v${current}`, gh)) {
    throw new Error(`the committed version v${current} has no tag: it was never released. Dispatch with bump none to release it, rather than skip it`);
  }
  if (!published(repo, `v${current}`, sha, gh)) {
    throw new Error(`v${current} is tagged on main's HEAD and not published: an earlier run failed after its tag. Re-run that run's failed jobs, or dispatch with bump none, rather than skip it`);
  }
  const wanted = what.version || next(root, what.bump);
  if (tagExists(repo, `v${wanted}`, gh)) throw new Error(`the tag v${wanted} exists: a tag is final, pick another version`);

  bumpFiles(root, wanted);
  const checked = check(root, `v${wanted}`);
  if (!checked.ok) throw new Error(`the bump left ${checked.lines.join(", ")}`);
  const bot = { GIT_AUTHOR_NAME: BOT.name, GIT_AUTHOR_EMAIL: BOT.email, GIT_COMMITTER_NAME: BOT.name, GIT_COMMITTER_EMAIL: BOT.email };
  for (const args of [["add", "--", ...FILES], ["commit", "-q", "-m", `App version ${wanted}`]]) {
    const run = git(args, bot);
    if (run.status !== 0) throw new Error(`git ${args[0]} failed: ${lastLine(run.stderr)}`);
  }
  const pushed = git(["push", "origin", "HEAD:refs/heads/main"]);
  if (pushed.status !== 0) {
    throw new Error(`the push to main was refused (no force, no rebase): main moved or a rule refused it; nothing is tagged. ${lastLine(pushed.stderr)}`);
  }
  const made = git(["rev-parse", "HEAD"]).stdout.trim();
  log(`pushed ${made} to main: App version ${wanted}`);
  return { sha: made, version: wanted };
}

function main() {
  const gh = (args) => {
    const run = spawnSync("gh", args, { encoding: "utf8" });
    if (run.error) return { status: 1, stdout: "", stderr: run.error.message };
    return { status: run.status, stdout: run.stdout, stderr: run.stderr };
  };
  const env = process.env;
  const out = release(
    {
      repo: env.GH_REPO,
      sha: env.GITHUB_SHA,
      event: env.GITHUB_EVENT_NAME,
      ref: env.GITHUB_REF,
      bump: env.BUMP ?? "",
      version: env.VERSION ?? "",
      skipAppCheck: env.SKIP_APP_CHECK === "true",
    },
    { gh, root: join(dirname(fileURLToPath(import.meta.url)), "..", ".."), log: (line) => console.log(line) },
  );
  console.log(`the release builds ${out.sha}${out.version ? `, App version ${out.version}` : ""}`);
  if (env.GITHUB_OUTPUT) appendFileSync(env.GITHUB_OUTPUT, `sha=${out.sha}\nversion=${out.version}\n`);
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
    process.exitCode = main();
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exitCode = 1;
  }
}
