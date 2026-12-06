//   GH_REPO=<owner/name> GH_TOKEN=<token> BUMP=<patch|minor|major|none> VERSION=<x.y.z or empty> \
//     SKIP_APP_CHECK=<true|false> node ci/release/bump.mjs
//
// A bump that would skip the committed version is refused: its tag missing (never released), or
// on HEAD with a draft (an earlier run failed after its tag; its "re-run failed jobs", or `none`,
// finishes it). A bump with nothing new since a release published on HEAD is refused too, unless
// an exact version asks for it: the same code under a new, final version every installed app
// updates to. A tag is final, so a taken version is refused before anything is written.
//
// Every check is a read that fails closed: a read that fails is a refusal, never a pass. The
// push's credentials are git's environment configuration of the `git push` child alone: never
// `.git/config`, never a command line, never another git child (a hook would read them).
import { appendFileSync, realpathSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { bump as bumpFiles, check, committedVersion, next } from "../../scripts/version.mjs";

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const BUMPS = ["patch", "minor", "major"];
const FILES = ["shell/tauri.conf.json", "shell/Cargo.toml", "Cargo.lock"];
const BOT = { name: "github-actions[bot]", email: "41898282+github-actions[bot]@users.noreply.github.com" };

const lastLine = (text) => text.trim().split("\n").at(-1) ?? "";
const short = (sha) => sha.slice(0, 12);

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
 * An older commit's run is accepted: a push of only documentation starts no app run
 * (`paths-ignore`), nor does a version commit this workflow pushed (a push with `GITHUB_TOKEN`
 * starts no run).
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

// Only a 404 is "no tag": a failed read taken as "no tag" would let a bump pass a taken version.
function tagExists(repo, tag, gh) {
  const read = gh(["api", `repos/${repo}/git/ref/tags/${tag}`]);
  if (read.status === 0) return true;
  if (/HTTP 404/.test(read.stderr)) return false;
  throw new Error(`could not read the tag ${tag}: ${lastLine(read.stderr)}`);
}

// A tag on `sha` itself whose release is a draft or missing is an earlier run that failed after
// its tag: a bump would skip its version.
function spent(repo, tag, sha, gh) {
  const at = gh(["api", `repos/${repo}/commits/${tag}`, "--jq", ".sha"]);
  if (at.status !== 0) throw new Error(`could not read the tag ${tag}'s commit: ${lastLine(at.stderr)}`);
  if (at.stdout.trim() !== sha) return { spent: true, onRunCommit: false, release: "unread" };
  const draft = gh(["release", "view", tag, "--json", "isDraft", "--jq", ".isDraft"]);
  if (draft.status === 0) {
    const release = draft.stdout.trim() === "false" ? "published" : "draft";
    return { spent: release === "published", onRunCommit: true, release };
  }
  if (lastLine(draft.stderr) === "release not found") return { spent: false, onRunCommit: true, release: "none" };
  throw new Error(`could not read the release ${tag}: ${lastLine(draft.stderr)}`);
}

export function pushAuth(token) {
  if (!token) return {};
  const basic = Buffer.from(`x-access-token:${token}`).toString("base64");
  return { GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "http.https://github.com/.extraheader", GIT_CONFIG_VALUE_0: `AUTHORIZATION: basic ${basic}` };
}

function gitIn(root) {
  return (args, env = {}) => {
    const run = spawnSync("git", ["-C", root, ...args], { encoding: "utf8", env: { ...process.env, ...env } });
    if (run.error) return { status: 1, stdout: "", stderr: run.error.message };
    return { status: run.status, stdout: run.stdout, stderr: run.stderr };
  };
}

// Every check comes before the push: no force on main, so a push cannot be undone.
export function release({ repo, sha, event, ref, bump, version, skipAppCheck }, { gh, root, log = () => {}, pushEnv = {} }) {
  if (!repo) throw new Error("no repository: set GH_REPO");
  if (!sha) throw new Error("no commit: GITHUB_SHA is not set");
  const what = plan({ event, ref, bump, version });
  if (what.kind === "tag") return { sha, version: committedVersion(root) };

  if (skipAppCheck) {
    log("the app run check is skipped (skip_app_check)");
  } else {
    const { problems, note } = appRun(repo, sha, gh);
    if (problems.length > 0) throw new Error(`${problems.join("; ")}: fix main, or dispatch with skip_app_check to release anyway`);
    log(note);
  }
  if (what.kind === "keep") return { sha, version: committedVersion(root) };

  const git = gitIn(root);
  const main = gh(["api", `repos/${repo}/git/ref/heads/main`, "--jq", ".object.sha"]);
  if (main.status !== 0) throw new Error(`could not read main's HEAD: ${lastLine(main.stderr)}`);
  const head = main.stdout.trim();
  if (head !== sha) {
    throw new Error(`main moved from ${sha} to ${head} since this run started: dispatch again (it bumps from the new HEAD), or with bump none if ${short(head)} is this release's version commit`);
  }
  const local = git(["rev-parse", "HEAD"]);
  if (local.status !== 0 || local.stdout.trim() !== sha) throw new Error(`the checkout is at ${local.stdout.trim() || "an unread commit"}, the run's commit is ${sha}`);

  const current = committedVersion(root);
  const tag = `v${current}`;
  if (!tagExists(repo, tag, gh)) {
    throw new Error(`the committed version ${tag} has no tag: it was never released. Dispatch with bump none to release it, rather than skip it`);
  }
  const state = spent(repo, tag, sha, gh);
  if (!state.spent) {
    const left = state.release === "draft" ? `the draft release ${tag} is left (gh release view ${tag})` : `no release ${tag} was made`;
    log(left);
    throw new Error(`${tag} is tagged on main's HEAD and not published, and ${left}: "re-run failed jobs" of that run still finishes ${tag}, or dispatch with bump none, rather than skip it`);
  }
  if (state.onRunCommit && !what.version) {
    throw new Error(`nothing new since ${tag}, published from main's HEAD: a bump would ship the same code as a new version. Give an exact version to do it anyway`);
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
  const pushed = git(["push", "origin", "HEAD:refs/heads/main"], pushEnv);
  if (pushed.status !== 0) {
    throw new Error(`the push to main was refused (no force, no rebase); nothing is tagged. git said:\n${pushed.stderr.trim()}`);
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
  const pushEnv = pushAuth(env.GH_TOKEN);
  if (pushEnv.GIT_CONFIG_VALUE_0) console.log(`::add-mask::${pushEnv.GIT_CONFIG_VALUE_0.split(" ").at(-1)}`);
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
    { gh, root: join(dirname(fileURLToPath(import.meta.url)), "..", ".."), log: (line) => console.log(line), pushEnv },
  );
  console.log(`the release builds ${out.sha}, App version ${out.version}`);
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
