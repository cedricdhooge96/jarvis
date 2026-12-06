// What each spec file starts the app with. Each spec gets its own `tauri-driver`, so its own app
// process, environment and data folder (see `wdio.conf.mjs`).
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, dirname, isAbsolute, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { harnessFiles } from "../ci/ssh-host/run.mjs";
import { commitFiles, flowLayer, ghStub, makeClone, NETWORK_FENCE, onPathOf, OPENER_NAMES, openerStub, originEnv, toolFreePath, withStep } from "./support.mjs";

/** `fixtures/working.json`. `JARVIS_ENGINE_ARGS` is split on whitespace: the path has none. */
const WORKING = fileURLToPath(new URL("../fixtures/working.json", import.meta.url));

/**
 * A scenario seeded with `fixtures/working.json` as it is, on the fake GitHub: the working state has passed the first
 * launch (`hud.workspace.setupPassed`; a seed takes no migration). A seed's local host has no tool paths (`Store::seed`),
 * so its helper probes the `PATH`: {@link sessionEnv} gives it the stub `gh` and the fake `claude` first.
 */
const seededRun = (ctx) => ({ engineArgs: `--seed ${WORKING} --github-url ${ctx.githubUrl}` });

/**
 * The engine's GitHub poll floor in the e2e app, in seconds (`--github-poll-floor`): a spec that waits for "the next probe"
 * waits this, not the minute of `MIN_POLL`. The engine bounds the flag to `--dev` and a loopback `--github-url` (Ruling
 * B-T10b, amended 2026-11-29), but a loopback proxy to the real GitHub (the merge try's reviewer proxy) would pass that
 * check too: this harness is what pairs the flag with the fake GitHub only ({@link withShortPoll} matches the fake's
 * exact URL and refuses a scenario with a `proxyUpstream`).
 */
export const SHORT_POLL_SECONDS = 3;

/** The one spec that keeps the real floor: it is the e2e app's proof that a probe is a minute apart (Review Focus 2). */
const REAL_POLL_SPEC = "prs";

/**
 * `engineArgs` of the scenario `name` with the short poll floor added, when the engine is on the fake GitHub at
 * `fakeUrl` (a whole `--github-url <fakeUrl>` word pair: another server or no URL take none), the spec is not
 * {@link REAL_POLL_SPEC} and the scenario is not `behindProxy` (the reviewer proxy, loopback but fronting the real
 * GitHub in the merge try: the engine's own loopback check would let the flag through, so only this refusal stops it).
 */
export function withShortPoll(name, engineArgs, fakeUrl, { behindProxy = false } = {}) {
  if (typeof engineArgs !== "string" || name === REAL_POLL_SPEC || behindProxy) {
    return engineArgs;
  }
  const words = engineArgs.split(/\s+/);
  const onTheFake = words.some((word, at) => word === "--github-url" && words[at + 1] === fakeUrl);
  return onTheFake ? `${engineArgs} --github-poll-floor ${SHORT_POLL_SECONDS}` : engineArgs;
}

/** The real tools no fake session may reach: the agent tool, the GitHub CLI and every browser opener. */
const GUARDED_TOOLS = ["claude", "gh", ...OPENER_NAMES];

/**
 * Throws when `path` (a session's `PATH`) resolves one of the machine's own tools (`realPath`'s, by default this
 * process's `PATH`): the first \`claude\`, \`gh\` or browser opener found must not be the one the machine itself finds.
 */
export function refuseRealTools(path, realPath = process.env.PATH ?? "") {
  for (const name of GUARDED_TOOLS) {
    const found = onPathOf(name, path);
    const real = onPathOf(name, realPath);
    if (found !== null && real !== null && realpathSync(found) === realpathSync(real)) {
      throw new Error(`the session's PATH reaches a real tool: ${name} at ${found}`);
    }
  }
}

/**
 * A fake session's \`PATH\` (user-flow P5 Task 16, fix round 1): \`<ctx.dir>/tools\` first, with the session's stub \`gh\`
 * and fake \`claude\` as \`gh\` and \`claude\` and an {@link openerStub} under each opener name (logging to
 * \`<ctx.dir>/opened.log\`), then {@link toolFreePath} of this process's \`PATH\`.
 */
export function fakeToolsPath(ctx) {
  const tools = join(ctx.dir, "tools");
  mkdirSync(tools, { recursive: true });
  for (const [name, target] of [
    ["gh", ctx.ghPath],
    ["claude", ctx.claudePath],
  ]) {
    if (!existsSync(join(tools, name))) {
      rmSync(join(tools, name), { force: true });
      symlinkSync(target, join(tools, name));
    }
  }
  for (const name of OPENER_NAMES) {
    writeFileSync(join(tools, name), openerStub(join(ctx.dir, "opened.log")), { mode: 0o755 });
  }
  return `${tools}${delimiter}${toolFreePath(join(ctx.dir, "tool-free-path"), process.env.PATH ?? "")}`;
}

/**
 * The environment a spec's app gets from its scenario \`made\` (\`wdio.conf.mjs\`, the scenario named \`name\`). A run that
 * really uses the real \`claude\` and GitHub (\`made.realTools: true\`, set beside each \`realEnv()\`) keeps the user's own
 * env as the scenario gave it, and says so in the log; the name decides nothing (\`acceptance-ssh\` on the fakes is fenced). Every other session gets, over its env, the
 * {@link NETWORK_FENCE} and \`BROWSER\` set to an opener stub; its \`PATH\`, \`SHELL\` and \`HOME\` are the scenario's, else
 * {@link fakeToolsPath}'s, {@link PLAIN_SHELL} and a temp folder; git takes only local files and never runs ssh; the
 * {@link HARNESS_SECRETS} are taken away; and it refuses to start when that \`PATH\` reaches a real tool
 * ({@link refuseRealTools}).
 */
export function sessionEnv(name, made, ctx) {
  if (made.realTools === true) {
    console.log(`${name} runs on the real claude and GitHub: no network fence, no opener stub, no tool guard`);
    return made.env ?? {};
  }
  const env = { ...made.env };
  env.PATH ??= fakeToolsPath(ctx);
  env.BROWSER ??= join(ctx.dir, "tools", "xdg-open");
  if (env.SHELL === undefined) {
    // No profile and no .bashrc of the user's: they would put the real claude back on the helper's PATH.
    mkdirSync(ctx.dir, { recursive: true });
    env.SHELL = join(ctx.dir, "login-shell");
    writeFileSync(env.SHELL, PLAIN_SHELL, { mode: 0o755 });
  }
  if (env.HOME === undefined) {
    // Not the user's home: no ~/.local/bin/claude for the probe, no ~/.gitconfig, no ~/.ssh.
    env.HOME = join(ctx.dir, "home");
    mkdirSync(env.HOME, { recursive: true });
  }
  env.GIT_ALLOW_PROTOCOL ??= "file";
  env.GIT_SSH_COMMAND = "false";
  refuseRealTools(env.PATH, ctx.realPath);
  return { ...env, ...NETWORK_FENCE, ...Object.fromEntries(HARNESS_SECRETS.map((name) => [name, undefined])) };
}

/**
 * The harness's own secrets, which a fake session's app never gets (\`sessionEnv\` sets each to \`undefined\`, and
 * \`definedEnv\` leaves it out): the GitHub and Anthropic tokens a developer may have set, and the ssh agent.
 */
export const HARNESS_SECRETS = [
  "GH_TOKEN",
  "GITHUB_TOKEN",
  "GH_ENTERPRISE_TOKEN",
  "GITHUB_ENTERPRISE_TOKEN",
  "ANTHROPIC_API_KEY",
  "ANTHROPIC_AUTH_TOKEN",
  "CLAUDE_CODE_OAUTH_TOKEN",
  "SSH_AUTH_SOCK",
];

/** \`env\` without the variables whose value is \`undefined\`: those \`sessionEnv\` takes away. */
export function definedEnv(env) {
  return Object.fromEntries(Object.entries(env).filter(([, value]) => value !== undefined));
}

/** Bytes that are no `store.json`: the engine must name the file, exit 4 and leave them as they are. */
export const CORRUPT_STORE = "{ this is not a store \u0000\n";

/** The name of the local host in a scenario's store, as a Linux first start names it. */
export const LOCAL_HOST = "This machine";

/**
 * The repositories of the fake boards, each connected with its Setup confirmed on `rows` (a
 * `repoSetup` doc's rows, as a proposal the user confirmed; none: the defaults) (`hud.repos`,
 * user-flow P1 Tasks 4 and 5, Ruling R13): a spec's Items start with no setup card, as before
 * the card, and the engine reads those rows (its reviewers, board words, dev server, …). The card
 * itself is `setup.e2e.mjs`'s (Task 15).
 */
export function confirmedRepos(rows = null) {
  const moved = Object.keys(rows ?? {}).filter((row) => MOVED_ROWS.includes(row));
  if (moved.length > 0) {
    throw new Error(`${moved.join(", ")} moved into the flows in user-flow P4: set it with a flows doc (storeWithLocalHost's flows, applyFlows)`);
  }
  const proposal = rows ? { setup: rows, sources: {}, noTests: false } : null;
  return Object.fromEntries(
    ["acme/demo", "acme/api"].map((repo) => [repo, { state: "confirmed", proposal, connectedAt: "2026-11-01T09:00:00.000Z" }]),
  );
}

/** The Setup rows that moved into the flows' steps in user-flow P4 (`engine/src/store/p4.rs`): a scenario sets them with a flows doc. */
const MOVED_ROWS = ["mergeMethod", "mergeAsk", "planWhen", "cherryPick", "design", "handOff", "instructions", "review"];

/**
 * A schema 3 `store.json` (the engine migrates it to the current schema on open: the gateway off on 18765,
 * no device, no skill override) with no batch and the one local host: its `claude` (`null`: the one on
 * PATH), its `gh`, its clone roots (`engine/src/store/mod.rs`) and, when given, its agents at once (else the
 * engine's default for a local host), and the fake boards' repositories confirmed on the Setup `rows`
 * ({@link confirmedRepos}), or the entries `repos` instead; the workspace has passed the first launch (user-flow P5), so
 * no spec but the first-launch one meets the setup screens. With `flows` (a `FlowLayer`, built with `withStep` of
 * `support.mjs`), each of those repositories has one taken `flows` doc of that layer (user-flow P4, D1): the step
 * values a scenario sets, as the Flows tab's Apply would have set them before the session.
 */
function storeWithLocalHost({ claudePath = null, ghPath, cloneRoots, agentsAtOnce, buildsAtOnce }, rows = null, { repos = confirmedRepos(rows), flows = null } = {}) {
  const settings = {
    claudePath,
    ghPath,
    cloneRoots,
    ...(agentsAtOnce === undefined ? {} : { agentsAtOnce }),
    ...(buildsAtOnce === undefined ? {} : { buildsAtOnce }),
  };
  const local = { name: LOCAL_HOST, kind: { type: "local" }, settings };
  // Setup passed (user-flow P5, D1): the first launch is the first-launch spec's alone. A schema 3 store keeps a
  // workspace it holds through the migrations (checked against the engine, Task 16).
  const hud = { run: null, items: {}, questions: {}, repos, workspace: { batches: {}, setupPassed: SEEDED_AT } };
  return JSON.stringify({ schema: 3, rev: 0, hud, inbox: flows === null ? {} : seededFlows(Object.keys(repos), flows), assets: {}, hosts: [local] });
}

/** When a seeded `flows` doc was written and taken: before any doc a session sends, so a spec's own doc is newer. */
const SEEDED_AT = "2026-11-01T09:00:00.000Z";

/** One taken `flows` doc of `layer` for each repository of `repos`, by id (an id as the HUD makes one: the time, the kind, a tag). */
export function seededFlows(repos, layer) {
  return Object.fromEntries(
    repos.map((repo) => [`${Date.parse(SEEDED_AT)}-flows-${repo.replace("/", "--")}`, { kind: "flows", repo, layer, at: SEEDED_AT, doneAt: SEEDED_AT, note: null }]),
  );
}

const REPO = fileURLToPath(new URL("..", import.meta.url));

/**
 * The test Setup of the Runs on the fakes (the engine's Run tests' `common::test_setup`): the
 * defaults with a reviewer list, so its Workers' reviewers are fixed (review 1, I3).
 */
const TEST_SETUP = { reviewers: { kind: "logins", logins: ["reviewer-a"] } };

/**
 * The on-demand tries, by `JARVIS_ACCEPTANCE` (unset or empty: no try runs, `wdio.conf.mjs` excludes them):
 * `agents` is the real Agents' try; `merge` and `merge-fake` the merge try (`specs/acceptance-merge.e2e.mjs`, Plan 3C, U15 step 3) on the test
 * project and on the fakes; `ssh` and `ssh-fake` the ssh try (`specs/acceptance-ssh.e2e.mjs`, Remote Part A Task 9) on the
 * container of `ci/ssh-host/` and on the stub `ssh`; `p5` the real P5 try (`specs/acceptance-p5.e2e.mjs`, user-flow P5:
 * the first launch on a throwaway machine with the real installers, the real sign-ins and the test repository's clone, and no batch).
 * The real tries of the finished phases (workers, P2, P3, P4) are gone: no workflow ran them, their verdicts are in
 * `docs/plans/*-acceptance*.md`, and the app changed under them (P3's Source, P4's flows).
 * Every try starts a hand-picked batch (a `list` source of its entry's `items`, 1 to {@link MAX_ITEMS}, each in the
 * entry's writable repository) with the entry's `agentsAtOnce` (1 to 4): the cost guard that replaces the caps.
 */
export const ACCEPTANCE = process.env.JARVIS_ACCEPTANCE || undefined;
if (ACCEPTANCE !== undefined && !["agents", "merge", "merge-fake", "ssh", "ssh-fake", "p5", "resources"].includes(ACCEPTANCE)) {
  throw new Error(
    `JARVIS_ACCEPTANCE is agents (the real Agents' try), merge (the merge try on the test project), merge-fake (on the fakes), p5 (the real P5 try), resources (the bounded-resources check on the fakes), ssh (the real ssh try) or ssh-fake (on the stub ssh), not ${JSON.stringify(ACCEPTANCE)}`,
  );
}

/**
 * The on-demand specs `wdio.conf.mjs` leaves out under the acceptance mode `mode`: the suite and
 * CI (no mode) run none;
 * `agents` runs `acceptance-agents.e2e.mjs` alone (`agents.e2e.mjs` covers the fakes);
 * `merge` and `merge-fake` run `acceptance-merge.e2e.mjs` alone; `ssh` and `ssh-fake` run `acceptance-ssh.e2e.mjs` alone;
 * `p5` runs `acceptance-p5.e2e.mjs` alone.
 */
export function excludedSpecs(mode) {
  return [
    ...(mode === "agents" ? [] : ["./specs/acceptance-agents.e2e.mjs"]),
    ...(mode === "merge" || mode === "merge-fake" ? [] : ["./specs/acceptance-merge.e2e.mjs"]),
    ...(mode === "ssh" || mode === "ssh-fake" ? [] : ["./specs/acceptance-ssh.e2e.mjs"]),
    ...(mode === "p5" ? [] : ["./specs/acceptance-p5.e2e.mjs"]),
    ...(mode === "resources" ? [] : ["./specs/acceptance-resources.e2e.mjs"]),
  ];
}

/** The most Items a hand-picked acceptance batch holds: the rate card's threshold of 10 asks before a larger source. */
const MAX_ITEMS = 10;

/**
 * Why a try's batch must not start from `config`, or `null` when it may: the cost guard that replaces the
 * caps. The entry names `items`, a hand-picked list of `min` to {@link MAX_ITEMS} refs (`owner/repo#n`, never
 * a URL or a search), and `agentsAtOnce`, a whole number from `low` to `high`. `name` is the entry's name.
 * The refs are tied to what the entry marks writable: each must be in one of `repos` (when given: the
 * writable repository, never another one), and each of `planted` (refs) must be among the items, so the try
 * never runs without the issue it plants or leaves a paid Worker free on a repository it must not write to.
 */
function batchRefusal(config, name, { low = 1, high = 4, min = 1, repos = null, planted = [] } = {}) {
  const items = config.items;
  if (!Array.isArray(items) || items.length < min || items.length > MAX_ITEMS || !items.every((ref) => typeof ref === "string" && /^[^/\s#]+\/[^/\s#]+#\d+$/.test(ref))) {
    return `the "${name}" entry's items are ${min} to ${MAX_ITEMS} refs \`owner/repo#n\` (the batch is a hand-picked list: the rate card asks before a larger source), not ${JSON.stringify(items ?? null)}`;
  }
  if (repos !== null) {
    const writable = repos.filter((repo) => typeof repo === "string").map((repo) => repo.toLowerCase());
    const foreign = items.filter((ref) => !writable.includes(ref.slice(0, ref.indexOf("#")).toLowerCase()));
    if (foreign.length > 0) {
      return `the "${name}" entry's items name ${foreign.join(", ")}, outside the writable repository ${JSON.stringify(repos.filter((repo) => typeof repo === "string"))}: every ref must be in it`;
    }
  }
  const missing = planted.filter((ref) => !items.some((item) => item.toLowerCase() === ref.toLowerCase()));
  if (missing.length > 0) {
    return `the "${name}" entry's items leave out the planted issue ${missing.join(", ")}`;
  }
  if (!wholeFrom(config.agentsAtOnce, low, high)) {
    return `the "${name}" entry's agentsAtOnce is a whole number from ${low} to ${high}, not ${JSON.stringify(config.agentsAtOnce ?? null)}`;
  }
  return null;
}

/** The `Source` of a try's batch: its entry's `items`, a `list`. */
export function listSource(config) {
  return { type: "list", refs: config.items };
}

/** Expands a leading `~` of each clone root to the home folder. */
function expandedRoots(roots) {
  return roots.map((root) => (root === "~" || root.startsWith("~/") ? join(homedir(), root.slice(1)) : root));
}

/**
 * The `workers` entry of `acceptance.local.json` in `dir` (the ssh try's batch and writable repository, D28):
 * `{scope, cloneRoots, items, agentsAtOnce, expectedCommand, writable}`, the clone roots defaulting to `~/Repositories`, `items` (the batch's hand-picked list)
 * to none and agents at once to 1; `expectedCommand` is the planted issue's exact command (D22). Throws only when the file or the entry
 * cannot be read: whether the try may run is {@link workersRefusal}'s, so the scenario still starts (with the
 * write guard) and the spec names the reason.
 */
export function workersConfig(dir = join(REPO, "e2e-app")) {
  const file = "acceptance.local.json";
  let config;
  try {
    config = JSON.parse(readFileSync(join(dir, file), "utf8"));
  } catch (error) {
    throw new Error(`the ssh try reads e2e-app/${file}'s "workers" entry (see acceptance.local.example.json): ${error.message}`);
  }
  const entry = config.workers;
  if (entry === null || typeof entry !== "object") {
    throw new Error(`e2e-app/${file} has no "workers" entry (see acceptance.local.example.json)`);
  }
  return {
    scope: entry.scope,
    cloneRoots: expandedRoots(entry.cloneRoots ?? ["~/Repositories"]),
    items: entry.items,
    agentsAtOnce: entry.agentsAtOnce ?? 1,
    expectedCommand: entry.expectedCommand,
    writable: entry.writable === true,
  };
}

/**
 * Why the real ssh try must not run with `config` ({@link workersConfig}, the `workers` entry), or `null` when it
 * may: the entry must say `writable: true` (the one condition under which the scenario leaves
 * out `--write-guard`), name a `repo` scope, start a hand-picked batch ({@link batchRefusal}: its
 * `items` in that repository, and 1 to 4 agents at once), and name the planted issue's
 * `expectedCommand`, the one call the relay's Allow is for (D22).
 */
export function workersRefusal(config) {
  if (config.writable !== true) {
    return 'the "workers" entry does not say "writable": true: its Worker writes to GitHub, so the try runs only on a repository marked writable';
  }
  if (config.scope?.type !== "repo") {
    return `the "workers" entry's scope is a repo scope ({"type": "repo", "repo": "owner/name"}), not ${JSON.stringify(config.scope?.type ?? null)}`;
  }
  if (typeof config.expectedCommand !== "string" || config.expectedCommand.trim() === "") {
    return `the "workers" entry names no expectedCommand: the planted issue's exact command, the one call the relay's Allow is for (D22), not ${JSON.stringify(config.expectedCommand ?? null)}`;
  }
  const batch = batchRefusal(config, "workers", { repos: [config.scope?.repo] });
  if (batch !== null) {
    return batch;
  }
  return null;
}

/**
 * The `agents` entry of `acceptance.local.json` in `dir` (the real Agents' try, Plan 2C Task 13,
 * Done-when 7): `{scope, cloneRoots, items, handOff, agentsAtOnce, writable}`, the clone
 * roots defaulting to `~/Repositories`, `items` the four planted issues (hand-picked, no default), `handOff` the
 * planted hand-off issue among them (no default) and
 * agents at once to 4 (the two Agents and the blocked Worker start at once). Throws only when the file
 * or the entry cannot be read: whether the try may run is {@link agentsRefusal}'s, so the
 * scenario still starts (with the write guard) and the spec names the reason.
 */
export function agentsConfig(dir = join(REPO, "e2e-app")) {
  const file = "acceptance.local.json";
  let config;
  try {
    config = JSON.parse(readFileSync(join(dir, file), "utf8"));
  } catch (error) {
    throw new Error(`the Agents' try reads e2e-app/${file}'s "agents" entry (see acceptance.local.example.json): ${error.message}`);
  }
  const entry = config.agents;
  if (entry === null || typeof entry !== "object") {
    throw new Error(`e2e-app/${file} has no "agents" entry (see acceptance.local.example.json)`);
  }
  return {
    scope: entry.scope,
    repo: entry.repo,
    cloneRoots: expandedRoots(entry.cloneRoots ?? ["~/Repositories"]),
    items: entry.items,
    handOff: entry.handOff ?? null,
    agentsAtOnce: entry.agentsAtOnce ?? 4,
    writable: entry.writable === true,
  };
}

/** Whether `value` is a whole number from `low` to `high`. */
function wholeFrom(value, low, high) {
  return Number.isInteger(value) && value >= low && value <= high;
}

/**
 * Why the real Agents' try must not run with `config` ({@link agentsConfig}), or `null` when it
 * may: the entry must say `writable: true` (the one condition under which the scenario leaves out
 * `--write-guard`: each Yes the try gives comments, links, moves a card or opens an issue), name a
 * `project` scope (`owner/number`: the On Hold move needs a board), name its writable `repo`, and start a
 * hand-picked batch ({@link batchRefusal}: at least the four planted `items`, all in `repo`, and 1 to 4 agents at once), and
 * name the planted hand-off issue `handOff` among them.
 */
export function agentsRefusal(config) {
  if (config.writable !== true) {
    return 'the "agents" entry does not say "writable": true: its Yes answers comment, link, move cards and open an issue on GitHub, so the try runs only on a project marked writable';
  }
  if (config.scope?.type !== "project" || typeof config.scope.project !== "string" || !/^[^/\s]+\/\d+$/.test(config.scope.project)) {
    return `the "agents" entry's scope is a project scope ({"type": "project", "project": "owner/number"}), not ${JSON.stringify(config.scope ?? null)}`;
  }
  if (typeof config.repo !== "string" || !/^[^/\s]+\/[^/\s]+$/.test(config.repo)) {
    return `the "agents" entry's repo is \`owner/name\`, the writable repository every item is in, not ${JSON.stringify(config.repo ?? null)}`;
  }
  const batch = batchRefusal(config, "agents", { min: 4, repos: [config.repo] });
  if (batch !== null) {
    return batch;
  }
  if (typeof config.handOff !== "string" || !config.items.some((ref) => ref.toLowerCase() === config.handOff.toLowerCase())) {
    return `the "agents" entry's handOff is the planted hand-off issue, one of its items (the try changes it to the Research flow before the start: the rater no longer picks the hand-off, user-flow P4 D5), not ${JSON.stringify(config.handOff ?? null)}`;
  }
  return null;
}

/**
 * The `merge` entry of `acceptance.local.json` in `dir` (the merge try on the test project, Plan 3C
 * Task 4): `{scope, repo, pr, issue, comment, cloneRoots, items, agentsAtOnce, writable, boardWords}` (`issue` is the planted PR's issue, which `items` must hold), the clone roots
 * defaulting to `~/Repositories`, agents at once to 1 (the fix round's one Worker, whose escalation takes its slot). `boardWords` (default null) are the
 * project's Status words `{done, progress, review, hold}`: since user-flow P1 a card moves only with
 * the Setup's Board row, which no setup read finds, so the try sets it from these words, and without
 * them it checks no card move. Throws only when the file or the
 * entry cannot be read: whether the try may run is {@link mergeRefusal}'s, so the scenario still
 * starts (with the write guard) and the spec names the reason.
 */
export function mergeConfig(dir = join(REPO, "e2e-app")) {
  const file = "acceptance.local.json";
  let config;
  try {
    config = JSON.parse(readFileSync(join(dir, file), "utf8"));
  } catch (error) {
    throw new Error(`the merge try reads e2e-app/${file}'s "merge" entry (see acceptance.local.example.json): ${error.message}`);
  }
  const entry = config.merge;
  if (entry === null || typeof entry !== "object") {
    throw new Error(`e2e-app/${file} has no "merge" entry (see acceptance.local.example.json)`);
  }
  return {
    scope: entry.scope,
    repo: entry.repo,
    pr: entry.pr,
    comment: entry.comment,
    cloneRoots: expandedRoots(entry.cloneRoots ?? ["~/Repositories"]),
    items: entry.items,
    issue: entry.issue,
    agentsAtOnce: entry.agentsAtOnce ?? 1,
    writable: entry.writable === true,
    boardWords: entry.boardWords ?? null,
  };
}

/** The merge try on the fakes: `prsBoard`'s project and PR #31, whatever the file says; its upstream reaches no GitHub. */
export const MERGE_FAKE = {
  scope: { type: "project", project: "acme/7" },
  repo: "acme/demo",
  pr: 31,
  comment: "A review thread stands for the user's comment here.",
  cloneRoots: [],
  items: ["acme/demo#21"],
  issue: 21,
  agentsAtOnce: 1,
  writable: true,
};

/** The merge try's entry under the acceptance mode `mode`. */
export function mergeEntry(mode = ACCEPTANCE, dir = undefined) {
  return mode === "merge-fake" ? MERGE_FAKE : mergeConfig(dir);
}

/**
 * Why the merge try must not run with `config` ({@link mergeConfig}), or `null` when it may: the
 * entry must say `writable: true` (it comments, pushes, merges and moves a card), name a `project`
 * scope (the card move needs a board), the planted PR's `repo` and `pr`, the `comment` the user
 * leaves on it, and a hand-picked batch ({@link batchRefusal}: its `items`, 1 to 2 agents at once: the fix
 * round's one Worker, with room for another). `boardWords`, when named, are four Status words.
 */
export function mergeRefusal(config) {
  if (config.writable !== true) {
    return 'the "merge" entry does not say "writable": true: it comments, pushes, merges and moves a card on GitHub, so the try runs only on a project marked writable';
  }
  if (config.scope?.type !== "project" || typeof config.scope.project !== "string" || !/^[^/\s]+\/\d+$/.test(config.scope.project)) {
    return `the "merge" entry's scope is a project scope ({"type": "project", "project": "owner/number"}), not ${JSON.stringify(config.scope ?? null)}`;
  }
  if (typeof config.repo !== "string" || !/^[^/\s]+\/[^/\s]+$/.test(config.repo)) {
    return `the "merge" entry's repo is \`owner/name\`, the planted PR's repository, not ${JSON.stringify(config.repo ?? null)}`;
  }
  if (!Number.isInteger(config.pr) || config.pr < 1) {
    return `the "merge" entry's pr is a PR number, the planted PR, not ${JSON.stringify(config.pr ?? null)}`;
  }
  if (typeof config.comment !== "string" || config.comment.trim() === "") {
    return `the "merge" entry's comment is the text the user leaves on the planted PR, not ${JSON.stringify(config.comment ?? null)}`;
  }
  if (!Number.isInteger(config.issue) || config.issue < 1) {
    return `the "merge" entry's issue is the planted PR's issue number, not ${JSON.stringify(config.issue ?? null)}`;
  }
  const batch = batchRefusal(config, "merge", { high: 2, repos: [config.repo], planted: [`${config.repo}#${config.issue}`] });
  if (batch !== null) {
    return batch;
  }
  const words = config.boardWords ?? null;
  const word = (value) => typeof value === "string" && value.trim() !== "";
  if (words !== null && !(typeof words === "object" && ["done", "progress", "review", "hold"].every((key) => word(words[key])))) {
    return `the "merge" entry's boardWords are the project's Status words {"done", "progress", "review", "hold"}, each a word, or none, not ${JSON.stringify(words)}`;
  }
  return null;
}

/** What Ruling 3C-P1's proxy forged on the merge try, for its record. */
export const MERGE_FORGED = ["the reviewer", "reviewDecision"];

/** What the merge try leaves unchecked, for its record (Ruling 3C-P1). */
export const MERGE_UNCHECKED = ["the NoReview ask", "missingApprovals: githubRules", "the real requestReviews mutation", "Resolve"];

/** What bounds the real Worker, for the record (Ruling 3C-P1). */
export const MERGE_BOUNDS =
  "The relay is not the safety bound: Workers run --permission-mode auto, and every permission card the try sees is Denied. Since user-flow P1 the Worker's session is locked (git cannot push to GitHub, gh is signed out) and the engine makes every GitHub write; the worker prompt and the test repository are the other bounds.";

/**
 * What the merge try answers of `question`, by its own `repo` field: `"setup"` (the repository's
 * setup card, user-flow P1: Looks right), `"trust"`, `"reviewer"`, or null for anything else,
 * another repository's ask above all.
 */
export function mergeRepoAsk(question, repo) {
  if (question?.item || question?.repo !== repo) {
    return null;
  }
  if (question.kind === "choice" && question.question === `${SETUP_CARD_LEAD}${repo}` && question.options?.[0] === LOOKS_RIGHT) {
    return "setup";
  }
  if (question.kind === "confirm" && question.question?.startsWith("Trust ")) {
    return "trust";
  }
  return question.kind === "choice" && question.question?.startsWith("Who reviews ") ? "reviewer" : null;
}

/** The setup card's question before the repository's name (`domain::setup_card`, board 3.5). */
export const SETUP_CARD_LEAD = "How Jarvis works in ";

/** The setup card's option that confirms the repository: its first, `data-option` 0. */
export const LOOKS_RIGHT = "Looks right";

/** The id of `repo`'s setup card (`QuestionId::of_setup`): `setup-<owner>--<name>`. */
export function setupCardId(repo) {
  const [owner, name] = repo.split("/");
  return `setup-${owner}--${name}`;
}

/** The rows of the setup card `question` that the setup read found in a file (`source: found`): `{name, value, file}` each. */
export function foundRows(question) {
  return (question?.setup?.rows ?? []).filter((row) => row.source === "found").map(({ name, value, file }) => ({ name, value, file: file ?? null }));
}

/** Whether an agent `row` stopped: no process, no status and an ended state (`domain::agents`'s table). */
function isStoppedRow(row) {
  return (row.pid ?? null) === null && (row.status ?? null) === null && ["done", "stopped"].includes(row.state);
}

/**
 * The live rows of `rows` (`claude agents --json --all`) the try must stop: each stored id of this Run
 * (`ids`), and every background row named `gh-*` whose cwd is under a planted clone (`clones`), so a
 * relay's copy under a new id, a start Stop aborted and a Worker the store cleared are all found. A
 * just-started row with no cwd counts by the planted Item's own names (`names`). Any other row is
 * never touched.
 */
export function rowsToStop(rows, { ids = [], clones = [], names = [] }) {
  const underClone = (cwd) => clones.some((clone) => cwd === clone || cwd.startsWith(`${clone}/`));
  const swept = (row) => row.kind === "background" && /^gh-/.test(row.name ?? "") && (typeof row.cwd === "string" ? underClone(row.cwd) : names.includes(row.name));
  return rows.filter((row) => typeof row.id === "string" && !isStoppedRow(row) && (ids.includes(row.id) || swept(row)));
}

/**
 * The merge try's times, in ms: `spec` its mocha timeout, of which `stopRoom` is kept for Stop, the
 * rows and the record. A timeout mocha reaches tears the session down while the body waits, so its
 * `finally`, the only thing that stops a paid Worker, would run late or never: every wait shares
 * one deadline, `spec - stopRoom` ({@link mergeTimeLeft}). `gate` and `step` cap one wait.
 */
export function mergeTimes(fake) {
  const minute = 60_000;
  return fake ? { gate: 3 * minute, step: 4 * minute, spec: 40 * minute, stopRoom: 15 * minute } : { gate: 20 * minute, step: 45 * minute, spec: 240 * minute, stopRoom: 15 * minute };
}

/** How long one wait capped at `step` may last at `now`, under the try's one `deadline`. */
export function mergeTimeLeft(deadline, step, now = Date.now()) {
  return Math.max(0, Math.min(step, deadline - now));
}

/** The Items of `items` but `itemId` with a live Worker (`working`, `blocked`): under `newItems: auto` a new card starts one unasked. */
export function otherLiveWorkers(items, itemId) {
  return Object.entries(items)
    .filter(([id, item]) => id !== itemId && ["working", "blocked"].includes(item.worker?.state))
    .map(([id]) => id);
}

/** GitHub's API: the only upstream the real merge try's proxy has, never read from a file. */
const GITHUB_API = "https://api.github.com";

/** The reviewer proxy's upstream under the mode `mode`: GitHub's API, or on the fakes the fake at `fakeUrl`. */
export function mergeUpstream(mode, fakeUrl) {
  return mode === "merge-fake" ? fakeUrl : GITHUB_API;
}

/**
 * The real tries' decision on a `permission` Question (D22): `"allow"` only for a `Bash` call whose
 * `command` is `expectedCommand`, character for character (the planted issue's one call); `"deny"`
 * for everything else. Since user-flow P1 no push and no `gh` call is ever Allowed: the agent's
 * session is locked (it cannot push, `gh` is signed out) and the engine pushes, opens the PR and
 * posts the replies, so a Worker that asks for either is refused. Pure: the spec reads the
 * Question and presses the card.
 */
export function relayDecision(question, { expectedCommand } = {}) {
  if (question?.kind !== "permission" || question.tool !== "Bash" || typeof question.command !== "string") {
    return "deny";
  }
  return typeof expectedCommand === "string" && expectedCommand !== "" && question.command === expectedCommand ? "allow" : "deny";
}

/**
 * Where `gh` keeps its login in `env`, as `gh` resolves it: `GH_CONFIG_DIR`, else
 * `$XDG_CONFIG_HOME/gh`, else `~/.config/gh`.
 */
export function ghConfigDir(env = process.env) {
  if (env.GH_CONFIG_DIR) {
    return env.GH_CONFIG_DIR;
  }
  return env.XDG_CONFIG_HOME ? join(env.XDG_CONFIG_HOME, "gh") : join(homedir(), ".config", "gh");
}

/**
 * The app's extra env in a real try, from the harness's own `env` (before the app's isolation): the
 * engine's info lines in the log, so the report can show the guard's; and the user's `gh` login and
 * `claude` config. The app's `XDG_CONFIG_HOME` is a temp folder (`wdio.conf.mjs`), where the user's `gh`
 * would look logged out; `GH_CONFIG_DIR` points it back at the login, while the app's own config stays
 * isolated. The session's `CLAUDE_CONFIG_DIR` is a temp folder too, where the user's `claude` would find no
 * login and no trust key: here it is the harness's own, `undefined` when the user sets none, which `spawn`
 * leaves out of the app's env, so `claude` reads its default config (`~/.claude.json`, claim 2).
 */
export function realEnv(env = process.env) {
  return {
    RUST_LOG: "jarvis_engine=info",
    // The real `claude` runs under the session's temp XDG_DATA_HOME: its updater would install
    // itself there and point the user's ~/.local/bin/claude into a folder the session deletes
    // (the 2A real try broke the user's `claude` so). No update in a session.
    GH_CONFIG_DIR: ghConfigDir(env),
    CLAUDE_CONFIG_DIR: env.CLAUDE_CONFIG_DIR,
    DISABLE_AUTOUPDATER: "1",
  };
}

/**
 * The real Agents' try (`specs/acceptance-agents.e2e.mjs`, `JARVIS_ACCEPTANCE=agents`): the real
 * GitHub and the user's own `claude`, `gh` and `claude` config, with
 * the `agents` entry's clone roots. `--write-guard` is left out only when the entry says
 * `writable: true`; otherwise the guard holds every write and start, and the spec refuses.
 */
export function acceptanceAgents(dir) {
  const { cloneRoots, writable } = agentsConfig(dir);
  return {
    engineArgs: writable ? "" : "--write-guard",
    env: realEnv(),
    realTools: true,
    store: storeWithLocalHost({ claudePath: null, ghPath: null, cloneRoots }),
  };
}

/**
 * The recorded acme board at the fake GitHub; the local host holds a clone of each repository
 * (trusted in the session's `CLAUDE_CONFIG_DIR`, `wdio.conf.mjs`), its `claude` is the fake one
 * and the repositories are set up on {@link TEST_SETUP}, so a Run rates the board's Items and waits at the
 * gate, asking no trust `confirm` and no reviewer `choice` (spec §9.1 asks neither any more).
 */
function acmeBoard(ctx) {
  return { engineArgs: `--github-url ${ctx.githubUrl}`, store: storeWithLocalHost(ctx, TEST_SETUP) };
}

/**
 * The Worker spec's run (`specs/workers.e2e.mjs`): the acme board as {@link acmeBoard} has it, but
 * `acme/demo`'s clone is not trusted, so the engine writes its trust key (spec §9.1), and the fake Workers
 * play `fixtures/claude-relay/workers/` (Plan 2B Task 4): gh-17's first turn takes 20 s (review
 * 1, I7), so a relaunch lands while it runs, and ends on a pending Bash call; the spec plays its
 * replies by stdin to the Allow, the `qa-serve:` message, the `qa:` answer and a message. The
 * fixture also holds a Deny reply the spec does not play: the Deny is pinned by the engine's tests
 * (`run_workers.rs`). acme/demo runs a dev server ({@link devServerIn}), so the QA follows the checks.
 */
function workers(ctx) {
  return {
    engineArgs: `--github-url ${ctx.githubUrl}`,
    store: storeWithLocalHost(ctx, { ...TEST_SETUP, devServer: devServerIn(ctx, WORKERS_DEV_PORT) }),
    untrusted: ["acme/demo"],
    workerFixtures: "claude-relay",
  };
}

/** The dev server port of the Worker spec's acme/demo (its Workers take the 16 ports above it). */
const WORKERS_DEV_PORT = 4300;

/**
 * A dev server row for acme/demo's clone of `ctx` on `port` (the engine's dev-server tests'
 * `fixtures/dev-server/server.mjs`, copied into the clone): a Worker's QA runs only with a dev
 * server (user-flow P1 Ruling R28: the checks pass, then the engine's QA server, bounded
 * resources Task 11). The script by its path in the clone: the QA server runs the command in
 * the Item's worktree, which holds no copy.
 */
function devServerIn(ctx, port) {
  const root = ctx.repoRoots?.["acme/demo"];
  let script = "server.mjs";
  if (root !== undefined) {
    script = join(root, "demo", "server.mjs");
    writeFileSync(script, readFileSync(fileURLToPath(new URL("../fixtures/dev-server/server.mjs", import.meta.url))));
  }
  // This node by its path: the helper's command PATH (the user's interactive shell's) may hold none.
  return { command: `${process.execPath} ${script} ${port}`, port, workerPorts: port + 1 };
}

/**
 * Plan 2C's test Setup (the engine's `common::agents_setup`): {@link TEST_SETUP}'s reviewers and the agents board's
 * words. Its hand-off rule and design check are flow values since user-flow P4: {@link AGENTS_FLOWS}.
 */
const AGENTS_SETUP = {
  ...TEST_SETUP,
  board: { words: { done: "Done", progress: "In Progress", review: "In Review", hold: "On Hold" }, fields: [] },
};

/** The hand-off rule's text, which is the Research flow's step R1 "Your instructions" since user-flow P4 (D5). */
export const HAND_OFF_TEXT = "Hand the issue to the payments team with the cause, its file and line, and the probe that proves it.";

/**
 * Plan 2C's flow values (the engine's `common::agents_setup`'s moved rows, as the store's migration puts them): step 4b
 * Design proposals on, with the design system `acme-ui`, in every code flow; the hand-off text as Research's R1
 * instructions (D5).
 */
export const AGENTS_FLOWS = withStep(withStep(flowLayer(), "design", { on: true, options: { system: "acme-ui" } }), "investigate", { instructions: HAND_OFF_TEXT }, { flows: ["research"] });

/**
 * The Agents' spec run (`specs/agents.e2e.mjs`, Plan 2C Task 12), and with `guard` its
 * write-guard variant (`specs/agents-guard.e2e.mjs`): the agents board at the fake GitHub
 * (`githubFolder`), the fake `claude` answering from `fixtures/claude-agents/` whole (its
 * ratings, its Agents and Workers), {@link AGENTS_SETUP} the repositories' Setup, and the engine's
 * info lines in the log (the guard's held mutations).
 */
function agentsBoard({ guard }) {
  return Object.assign(
    (ctx) => ({
      engineArgs: `${guard ? "--write-guard " : ""}--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost(ctx, AGENTS_SETUP, { flows: AGENTS_FLOWS }),
      env: { RUST_LOG: "jarvis_engine=info" },
      claudeFolder: "claude-agents",
    }),
    { githubFolder: "github-agents" },
  );
}

/**
 * Plan 3A's test Setup: {@link TEST_SETUP} with the board's words named (as the engine's
 * `common::board_setup()` has them), so a merge's follow-up moves the card.
 */
export const PRS_SETUP = { ...TEST_SETUP, board: { words: { done: "Done", progress: "In Progress", review: "In Review", hold: "On Hold" }, fields: [] } };

/**
 * The PRs' spec run (`specs/prs.e2e.mjs`, Plan 3A Task 15; `specs/repo-settings.e2e.mjs`, Plan 3B
 * Task 13), and with `guard` its write-guard variant (`specs/prs-guard.e2e.mjs`): Plan 3A's board
 * and PRs at the fake GitHub (`githubFolder`, `fixtures/github-prs/`), the fake `claude` answering
 * from `fixtures/claude-prs/` whole (it holds no rating file, so each rating is the fake's default;
 * its Workers `gh-21`, `gh-22`), and {@link PRS_SETUP} the repositories' Setup.
 */
function prsBoard({ guard }) {
  return Object.assign(
    (ctx) => ({
      engineArgs: `${guard ? "--write-guard " : ""}--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost(ctx, PRS_SETUP),
      env: { RUST_LOG: "jarvis_engine=info" },
      claudeFolder: "claude-prs",
    }),
    { githubFolder: "github-prs" },
  );
}

const prs = prsBoard({ guard: false });

/**
 * The rater plan's boards on the fakes (Task 13): the acme board's local host, clones and
 * {@link TEST_SETUP}, a board of its own at the fake GitHub (`githubFolder`) and the fake
 * `claude` answering from one folder whole (`claudeFolder`: its ratings, `workers/`, and the
 * planner's `plan-review/` or the routing's `probe.json`), with the engine's info lines in the log.
 */
function raterBoard(folder) {
  return Object.assign(
    (ctx) => ({
      engineArgs: `--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost(ctx, TEST_SETUP),
      env: { RUST_LOG: "jarvis_engine=info" },
      claudeFolder: `claude-${folder}`,
    }),
    { githubFolder: `github-${folder}` },
  );
}

/**
 * The merge try's run (`specs/acceptance-merge.e2e.mjs`), always at the reviewer proxy
 * (`ctx.proxyUrl`, {@link mergeUpstream}). `--write-guard` is left out only for an entry
 * {@link mergeRefusal} lets through; otherwise the guard holds every write, and the spec refuses. On
 * the real project the user's `claude`, `gh` and config, as {@link acceptanceAgents} has them; on
 * the fakes {@link prsBoard}'s folders and {@link PRS_SETUP}.
 */
export function acceptanceMerge(mode, ctx, dir) {
  const entry = mergeEntry(mode, dir);
  const engineArgs = `${mergeRefusal(entry) === null ? "" : "--write-guard "}--github-url ${ctx.proxyUrl}`;
  if (mode === "merge-fake") {
    return { ...prsBoard({ guard: false })(ctx), engineArgs, store: storeWithLocalHost(ctx, PRS_SETUP) };
  }
  // No repository connected: the planted PR's repository asks its setup card, which the try confirms.
  return { engineArgs, env: realEnv(), realTools: true, store: storeWithLocalHost({ claudePath: null, ghPath: null, cloneRoots: entry.cloneRoots }, null, { repos: {} }) };
}

/**
 * The files the setup spec's clone of acme/demo commits on top of its first commit (`specs/setup.e2e.mjs`,
 * user-flow P1 Task 15): a package with a lock file, so the setup read finds the install `npm ci`
 * and the Check `npm run test` (`domain::setup_detect`); an `.npmrc` that keeps npm off the network;
 * and a test that fails on its first run in a worktree and passes after it. Its mark is a file the
 * `.gitignore` ignores, so the second run sees no change not committed (Ruling R26).
 */
export const SETUP_CLONE_FILES = {
  "package.json": `${JSON.stringify({ name: "demo", version: "1.0.0", private: true, scripts: { test: "node check.mjs" } }, null, 2)}\n`,
  "package-lock.json": `${JSON.stringify({ name: "demo", version: "1.0.0", lockfileVersion: 3, requires: true, packages: { "": { name: "demo", version: "1.0.0" } } }, null, 2)}\n`,
  ".npmrc": "audit=false\nfund=false\nupdate-notifier=false\n",
  ".gitignore": "node_modules/\n.check-ran\n",
  "check.mjs": [
    "// The fake test of the setup spec: it fails once in a worktree, then passes.",
    'import { existsSync, writeFileSync } from "node:fs";',
    'const mark = new URL("./.check-ran", import.meta.url);',
    "if (!existsSync(mark)) {",
    '  writeFileSync(mark, "");',
    '  console.error("1 failing: GET /health answers 500");',
    "  process.exit(1);",
    "}",
    'console.log("1 passing: GET /health answers 200");',
    "",
  ].join("\n"),
};

/** The line the setup spec's check prints when it fails: its fix round carries it. */
export const SETUP_CHECK_FAILS = "1 failing: GET /health answers 500";

/**
 * The commit {@link SETUP_CLONE_FILES} make on top of the first commit `5f06c59…`, always this SHA (fixed
 * author, date and message): the commit gh-41's `READY:` lines name (`fixtures/claude-setup/`).
 */
export const SETUP_COMMIT = "4d515c9b07531f14dda6e1eb2d810072ac818d4e";

/** Commits {@link SETUP_CLONE_FILES} in the clone `clone`; resolves with the commit's SHA. */
export function commitSetupFiles(clone) {
  return commitFiles(clone, SETUP_CLONE_FILES, "a package with a test");
}

/**
 * A shell for the app's `SHELL` that reads no profile: called as `-lc <script>` (the helper's login
 * environment) or `-ilc <script>` (its command `PATH`, `helper::shell_path`), it runs the script
 * with the environment it was given, so the helper runs a repository's commands on the `PATH` the
 * session gave the app. A runner's login profile would reset `PATH` and drop the folder
 * `actions/setup-node` put `npm` in (the ssh-host scenario's login shell does the same).
 */
export const PLAIN_SHELL = '#!/bin/sh\nexec /bin/sh -c "$2"\n';

/**
 * The setup spec's run (`specs/setup.e2e.mjs`, user-flow P1 Task 15): one Todo Item, acme/demo#41,
 * on its own board at the fake GitHub (`fixtures/github-setup/`), the fake `claude` answering from
 * `fixtures/claude-setup/` (the default rating and setup call: no dev server; gh-41's `READY:`,
 * then its fix round's), and acme/demo's clone with {@link SETUP_CLONE_FILES} committed. No
 * repository is seeded connected (Ruling R13 seeds the other specs'): acme/demo's first Item
 * connects it, the engine reads its Setup and asks the setup card. The app's `SHELL` is
 * {@link PLAIN_SHELL}, written in the scenario's folder: the checks' `npm` is the session's.
 */
const setup = Object.assign(
  (ctx) => {
    const root = ctx.repoRoots?.["acme/demo"];
    if (root !== undefined) {
      commitSetupFiles(join(root, "demo"));
    }
    mkdirSync(ctx.dir, { recursive: true });
    const shell = join(ctx.dir, "plain-shell");
    writeFileSync(shell, PLAIN_SHELL, { mode: 0o755 });
    return {
      engineArgs: `--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost(ctx, null, { repos: {} }),
      env: { SHELL: shell, RUST_LOG: "jarvis_engine=info" },
      claudeFolder: "claude-setup",
    };
  },
  { githubFolder: "github-setup" },
);

/**
 * The files the plan, review and permission spec's clone of acme/demo commits on top of its first
 * commit (`specs/plan-review-permission.e2e.mjs`, user-flow P2 Task 16): a check that passes at
 * once and writes nothing, so the Checks step passes on each commit the Worker names.
 */
export const P2_CLONE_FILES = {
  "check.mjs": '// The plan, review and permission spec\'s check: it passes.\nconsole.log("1 passing: GET /health answers 200");\n',
};

/** The command the fake Worker gh-41 is held on first, and the words the spec keeps of the second (`fixtures/claude-plan-review-permission/`). */
export const P2_HELD = "npm run e2e:smoke";

/**
 * The Setup of the plan, review and permission spec's acme/demo: {@link TEST_SETUP} with Ask for every command (D9,
 * the acceptance's mode) and one Check (this node by its path: the helper's command PATH may hold none, as
 * {@link devServerIn} has it). Its plan rule and Review step are flow values: {@link p2Flows}.
 */
export function p2Setup() {
  return {
    ...TEST_SETUP,
    checks: [`${process.execPath} check.mjs`],
    permissionMode: "ask",
  };
}

/**
 * The P2 flow values over `layer` (a `FlowLayer`), in every code flow: step 5 Plan runs always (a plan for every Item);
 * step 9 Review has two reviewers, the default Claude reviewer and the Command reviewer of `reviewer` (its argv),
 * blocking on Critical and Important findings, two fix rounds ({@link p2Review}).
 */
export function p2Flows(layer, { reviewer }) {
  return withStep(withStep(layer, "plan", { runWhen: { kind: "always" } }), "review", { options: p2Review(reviewer) });
}

/**
 * The plan, review and permission spec's run (`specs/plan-review-permission.e2e.mjs`, user-flow P2
 * Task 16): the setup spec's board (`fixtures/github-setup/`, one Todo #41 of acme/demo), acme/demo
 * connected on {@link p2Setup} and {@link p2Flows}, its clone with {@link P2_CLONE_FILES} committed, and the fake `claude`
 * answering from `fixtures/claude-plan-review-permission/` (the planner's plan in the plan-item
 * skill's shape, gh-41 held on a call twice, the Claude reviewer's Critical finding once). The
 * command reviewer is `fake-reviewer` beside the fake `claude`, answering from the set's `reviewer/`
 * (one Minor finding), each call logged to `<scenario dir>/reviewer.log`. The app's `SHELL` is
 * {@link PLAIN_SHELL}, as the setup scenario's.
 */
const planReviewPermission = Object.assign(
  (ctx) => {
    const root = ctx.repoRoots?.["acme/demo"];
    if (root !== undefined) {
      commitFiles(join(root, "demo"), P2_CLONE_FILES, "a check that passes");
    }
    mkdirSync(ctx.dir, { recursive: true });
    const shell = join(ctx.dir, "plain-shell");
    writeFileSync(shell, PLAIN_SHELL, { mode: 0o755 });
    const fixtures = fileURLToPath(new URL("../fixtures/claude-plan-review-permission", import.meta.url));
    return {
      engineArgs: `--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost(ctx, p2Setup(), { flows: p2Flows(flowLayer(), { reviewer: [join(dirname(ctx.claudePath), "fake-reviewer")] }) }),
      env: {
        SHELL: shell,
        RUST_LOG: "jarvis_engine=info",
        FAKE_REVIEWER_FIXTURES: join(fixtures, "reviewer"),
        FAKE_REVIEWER_LOG: join(ctx.dir, "reviewer.log"),
      },
      claudeFolder: "claude-plan-review-permission",
    };
  },
  { githubFolder: "github-setup" },
);

/**
 * A Review step with no reviewer (user-flow P2 Task 7): the step is skipped, "no reviewers set". For
 * a scenario whose clone is no git repository, where a reviewer cannot read the change's diff.
 */
export const NO_REVIEWERS = { reviewers: [], blocksOn: ["critical", "important"], fixRounds: 2 };

/** {@link NO_REVIEWERS} as step 9's options in every code flow (a flow value since user-flow P4). */
export const NO_REVIEWERS_FLOWS = withStep(flowLayer(), "review", { options: NO_REVIEWERS });

/**
 * The plan, review and permission spec's Review step (Ruling R50): the default Claude reviewer (another model than the Worker's,
 * real) and the command reviewer `reviewer` (its argv), blocking on
 * Critical and Important findings, two fix rounds.
 */
export function p2Review(reviewer) {
  return {
    reviewers: [
      { kind: "claude", class: null, effort: null },
      { kind: "command", preset: "custom", argv: reviewer },
    ],
    blocksOn: ["critical", "important"],
    fixRounds: 2,
  };
}

/** The `ssh` alias the ssh-host spec adds (`specs/ssh-host.e2e.mjs`): a host of the stub `ssh`. */
export const SSH_ALIAS = "acme-box";

/** The port of the `QA:` links gh-17 writes on the ssh host (`fixtures/claude-ssh/workers/gh-17.json`): the QA tunnel's. */
export const SSH_QA_PORT = 4120;

/** The dev server port of acme/demo on the ssh host (its Workers take the 16 ports above it). */
const SSH_DEV_PORT = 4340;

/** The helper build's folder for this machine, as `host::helpers::Target::triple` names it: what `uname -sm` reads on the stub's host. */
const HELPER_TRIPLES = { x64: "x86_64-unknown-linux-musl", arm64: "aarch64-unknown-linux-musl" };

/**
 * Where the ssh-host scenario puts the machine behind {@link SSH_ALIAS}, under `dir` (the session's
 * `ctx.dir`, which the spec reads from `JARVIS_E2E_SCENARIO_DIR`): `path`, the one folder put first on
 * the app's PATH, holding only `ssh`; `bin`, the host's tools (the fake `claude`, the stub `gh`);
 * `loginShell`, its `$SHELL`; `homes`, the stub's `STUB_SSH_HOME`; `helpers`, the engine's
 * `--helpers-dir`; `log`, the stub's `STUB_SSH_LOG`; `clone`, acme/demo's clone in a usual folder of
 * the alias's home; `helper`, where the app installs its helper there; `cut`, the file whose being
 * there fails the link (the ssh try on the fakes, {@link acceptanceSsh}).
 */
export function sshSite(dir) {
  const homes = join(dir, "homes");
  const home = join(homes, SSH_ALIAS);
  return {
    path: join(dir, "path"),
    bin: join(dir, "bin"),
    loginShell: join(dir, "login-shell"),
    homes,
    helpers: join(dir, "helpers"),
    log: join(dir, "ssh.log"),
    clone: join(home, "Repositories", "demo"),
    helper: join(home, ".local", "share", "jarvis-app", "bin", "jarvis-engine"),
    cut: join(dir, "cut"),
  };
}

/**
 * The ssh-host spec's run (`specs/ssh-host.e2e.mjs`, Remote Part A Task 8): the acme board as
 * {@link acmeBoard} has it, but acme/demo's clone lives only behind {@link SSH_ALIAS}, which the spec
 * adds through Settings. No engine seam: the engine runs the `ssh` on its PATH, as a release app
 * does, and the scenario puts a wrapper of the stub (`target/debug/stub-ssh`) first there. The
 * wrapper pins the host's PATH to its tools and its `$SHELL` to a login shell that reads no profile
 * of this machine's (an `/etc/profile` resets a pinned PATH). The helper is installed by the app
 * itself, from a `--helpers-dir` whose build for this machine is the app's own engine (a later
 * `--helpers-dir` in `JARVIS_ENGINE_ARGS` is the one the engine takes). gh-17 plays
 * `fixtures/claude-ssh/workers/`, each step held by a state the spec moves on, never a time: its
 * first turn ends on a `QUESTION:` (the link is cut while it waits on it), the answer brings a
 * `QA:` line on {@link SSH_QA_PORT}, a QA pass a second `QUESTION:` (the QA address is set
 * meanwhile), and its answer a second `QA:` line. The engine's info lines go to the log: its
 * "reconciled the host's Workers" line, once per connection. With `cut`, the wrapper fails as a
 * refused link (exit 255, ssh's own line) while {@link sshSite}'s `cut` file is there. The clone
 * there is no git repository (a `.git/config` the scan reads), so its Setup runs no reviewer
 * ({@link NO_REVIEWERS}): the Review step is skipped, as it reads the change's diff with `git`.
 */
function sshHost(ctx, { cut = false } = {}) {
  const site = sshSite(ctx.dir);
  const triple = HELPER_TRIPLES[process.arch];
  if (!triple) {
    throw new Error(`the ssh-host scenario has no helper build for ${process.arch}`);
  }
  for (const folder of [site.path, site.bin, join(site.helpers, triple), join(site.clone, ".git"), site.homes]) {
    mkdirSync(folder, { recursive: true });
  }
  symlinkSync(ctx.claudePath, join(site.bin, "claude"));
  symlinkSync(ctx.ghPath, join(site.bin, "gh"));
  writeFileSync(site.loginShell, '#!/bin/sh\nexec /bin/sh -c "$2"\n', { mode: 0o755 });
  const refused = cut ? `[ -e '${site.cut}' ] && { echo 'ssh: connect to host ${SSH_ALIAS} port 22: Connection refused' >&2; exit 255; }\n` : "";
  writeFileSync(
    join(site.path, "ssh"),
    `#!/bin/sh\n${refused}PATH='${site.bin}:/usr/bin:/bin' SHELL='${site.loginShell}' STUB_SSH_HOME='${site.homes}' STUB_SSH_LOG='${site.log}' exec '${ctx.stubSsh}' "$@"\n`,
    { mode: 0o755 },
  );
  symlinkSync(ctx.engine, join(site.helpers, triple, "jarvis-engine"));
  writeFileSync(join(site.clone, ".git", "config"), `[remote "origin"]\n\turl = git@github.com:acme/demo.git\n`);
  // A dev server on the host (user-flow P1 Ruling R28: a Worker's QA runs only with one): the
  // engine's dev-server fixture in the clone, `node` on the host's pinned PATH, started by a
  // script that holds its port, as a server with its port in its own config does. Its command
  // names no port, so the session serves the QA (`qa-serve:`, ruling R15 of bounded resources
  // Task 11): on the stub's one machine the engine's QA server and the QA tunnel would take the
  // same local port, while a real ssh host serves on its own.
  const node = (process.env.PATH ?? "").split(delimiter).map((folder) => join(folder, "node")).find((path) => existsSync(path));
  symlinkSync(node, join(site.bin, "node"));
  writeFileSync(join(site.clone, "server.mjs"), readFileSync(fileURLToPath(new URL("../fixtures/dev-server/server.mjs", import.meta.url))));
  writeFileSync(join(site.clone, "serve-dev"), `#!/bin/sh\nexec node server.mjs ${SSH_DEV_PORT}\n`, { mode: 0o755 });
  const devServer = { command: join(site.clone, "serve-dev"), port: SSH_DEV_PORT, workerPorts: SSH_DEV_PORT + 1 };
  const local = { claudePath: ctx.claudePath, ghPath: ctx.ghPath, cloneRoots: ctx.cloneRoots.filter((root) => root !== ctx.repoRoots["acme/demo"]) };
  return {
    engineArgs: `--github-url ${ctx.githubUrl} --helpers-dir ${site.helpers}`,
    store: storeWithLocalHost(local, { ...TEST_SETUP, devServer }, { flows: NO_REVIEWERS_FLOWS }),
    env: { PATH: `${site.path}${delimiter}${fakeToolsPath(ctx)}`, RUST_LOG: "jarvis_engine=info" },
    workerFixtures: "claude-ssh",
  };
}

/**
 * The ssh try on the fakes (`JARVIS_ACCEPTANCE=ssh-fake`): the acme board's acme/demo, whose clone is
 * behind {@link SSH_ALIAS} alone, from the hand-picked list of its issue #17; the relay set's planted call
 * (`fixtures/claude-relay/workers/gh-17.json`).
 */
export const SSH_FAKE = {
  scope: { type: "repo", repo: "acme/demo" },
  cloneRoots: [],
  items: ["acme/demo#17"],
  agentsAtOnce: 1,
  expectedCommand: "npm install --save-exact left-pad",
  writable: true,
};

/**
 * The ssh try's entry under the acceptance mode `mode`: {@link SSH_FAKE} on the fakes; else the
 * `workers` entry of `acceptance.local.json` in `dir` ({@link workersConfig}), whose refusal is the
 * ssh try's ({@link workersRefusal}): the ssh try's batch is that entry's `items`, one agent at once.
 */
export function sshEntry(mode = ACCEPTANCE, dir = undefined) {
  if (mode === "ssh-fake") {
    return SSH_FAKE;
  }
  const config = workersConfig(dir);
  return { ...config, agentsAtOnce: 1 };
}

/**
 * Whether a run under the acceptance mode `mode` removes the ssh try's container, network, volume and
 * key when it ends (`wdio.conf.mjs`, `ci/ssh-host/run.mjs down`): the real ssh try only, whose volume
 * holds the login copy (R21). The fakes have no container.
 */
export function tearsDownSshHost(mode) {
  return mode === "ssh";
}

/** The helper build the real ssh try installs on the container: `cargo build -p jarvis-engine --release --target x86_64-unknown-linux-musl`. */
export const MUSL_HELPER = join(REPO, "target", "x86_64-unknown-linux-musl", "release", "jarvis-engine");

/** The real ssh try's folders under the session's `dir`: `path`, first on the app's PATH; `helpers`, the engine's `--helpers-dir`; `noClones`, the local host's one, empty, clone root. */
export function sshTrySite(dir) {
  return { path: join(dir, "path"), helpers: join(dir, "helpers"), noClones: join(dir, "no-clones") };
}

/** `value` as one single-quoted shell word. */
function quoted(value) {
  return `'${value.replaceAll("'", "'\\''")}'`;
}

/** The first `name` on `PATH`, or `/usr/bin/<name>`. */
function onPath(name) {
  const found = (process.env.PATH ?? "")
    .split(delimiter)
    .filter(Boolean)
    .map((folder) => join(folder, name))
    .find((path) => existsSync(path));
  return found ?? join("/usr/bin", name);
}

/**
 * The ssh try's run (`specs/acceptance-ssh.e2e.mjs`, Remote Part A Task 9), by the acceptance mode
 * `mode`. On the fakes (`ssh-fake`): the ssh-host scenario ({@link sshHost}) with its cut, and the relay
 * set's gh-17, which works 20 s, asks the planted call, has its QA and opens its PR. On the container
 * (`ssh`): the real `ssh`, through a wrapper first on the app's PATH that adds `-F` and the scratch
 * config of `ci/ssh-host/run.mjs up` (`harness.config`), so the user's ssh config and known_hosts
 * are never read; the engine's later `--helpers-dir` holds the musl build (`helper`, as Ubuntu
 * 24.04's glibc is older than this PC's); the local host's one clone root is an empty folder (no
 * roots would scan the home's usual folders, where the test repository's clone may be), so the
 * container is the repository's only host; the user's `claude` and `gh` as the Agents' try has them,
 * and `--write-guard` unless the `workers` entry in `dir` says `writable: true`.
 */
export function acceptanceSsh(mode, ctx, { dir = undefined, harness = harnessFiles(), helper = MUSL_HELPER, ssh = onPath("ssh") } = {}) {
  if (mode === "ssh-fake") {
    return { ...sshHost(ctx, { cut: true }), workerFixtures: "claude-relay" };
  }
  const { writable } = workersConfig(dir);
  const site = sshTrySite(ctx.dir);
  const triple = join(site.helpers, "x86_64-unknown-linux-musl");
  for (const folder of [site.path, triple, site.noClones]) {
    mkdirSync(folder, { recursive: true });
  }
  writeFileSync(join(site.path, "ssh"), `#!/bin/sh\nexec ${quoted(ssh)} -F ${quoted(harness.config)} "$@"\n`, { mode: 0o755 });
  symlinkSync(helper, join(triple, "jarvis-engine"));
  return {
    engineArgs: `${writable ? "" : "--write-guard "}--helpers-dir ${site.helpers}`,
    env: { ...realEnv(), PATH: `${site.path}${delimiter}${process.env.PATH}` }, realTools: true,
    store: storeWithLocalHost({ claudePath: null, ghPath: null, cloneRoots: [site.noClones] }),
  };
}

/** The repositories of `repos` whose clone the session's `.claude.json` trusts: all but the scenario's `untrusted`. */
export function trustedRepos(scenario, repos) {
  const untrusted = scenario.untrusted ?? [];
  return repos.filter((repo) => !untrusted.includes(repo));
}

/**
 * The folder the session's fake GitHub serves (its `--fixtures`): `fixtures/<githubFolder>` when
 * the scenario names one (Plan 2C's board, `github-agents`), else the shared `fixtures/github`.
 * Read off the `SCENARIOS` entry before the fake starts, so a function scenario carries it as a
 * property of the function (`Object.assign((ctx) => ({ ... }), { githubFolder })`).
 */
export function githubFixtures(scenario, fixtures = join(REPO, "fixtures")) {
  return join(fixtures, scenario.githubFolder ?? "github");
}

/**
 * The `FAKE_CLAUDE_FIXTURES` folder of a session: `fixtures/claude` itself; `fixtures/<claudeFolder>`
 * whole, ratings and `workers/` alike, when the scenario names one (Plan 2C's `claude-agents`);
 * or, when it names `workerFixtures`, a folder made under `dir` with links to `fixtures/claude`'s
 * rating fixtures and its `qa/` (the QA author's plans, whatever the set) and to
 * `fixtures/<workerFixtures>/workers` (the slow and relay sets hold only `workers/`; the fake
 * reads all from one folder). A scenario names one of the two at most.
 */
export function claudeFixtures(scenario, dir, fixtures = join(REPO, "fixtures")) {
  if (scenario.claudeFolder !== undefined && scenario.workerFixtures !== undefined) {
    throw new Error("a scenario names claudeFolder or workerFixtures, not both: the fake reads one folder");
  }
  if (scenario.claudeFolder !== undefined) {
    return join(fixtures, scenario.claudeFolder);
  }
  const ratings = join(fixtures, "claude");
  if (scenario.workerFixtures === undefined) {
    return ratings;
  }
  mkdirSync(dir, { recursive: true });
  for (const name of readdirSync(ratings).filter((entry) => entry !== "workers")) {
    symlinkSync(join(ratings, name), join(dir, name));
  }
  symlinkSync(join(fixtures, scenario.workerFixtures, "workers"), join(dir, "workers"));
  return dir;
}

/** The batches spec's machine: three agents at once on the local host (its default is two). */
export const BATCHES_MACHINE_AGENTS = 3;

/**
 * The batches spec's builds at once on that machine: the most there is, so the agents at once stay its one limit
 * (issue #35). Auto (its memory over 4 GiB) can be no more than the three long Worker turns, and a check that lands
 * at Resume would then wait for a build place behind them (bounded resources, Task 10; `build_limit` tests the places).
 */
const BATCHES_MACHINE_BUILDS = 8;

/** The file each run of the batches spec's Check appends its working folder to, in the scenario's folder. */
export const BATCHES_CHECK_LOG = "checks.log";

/** The batches spec's Check: one line per run, its working folder (the Worker's worktree), in {@link BATCHES_CHECK_LOG}; it passes. */
const BATCHES_CHECK = `import { appendFileSync } from "node:fs";
appendFileSync(new URL("./${BATCHES_CHECK_LOG}", import.meta.url), process.cwd() + "\\n");
console.log("1 passing");
`;

/**
 * The batches spec's run (`specs/batches.e2e.mjs`, user-flow P3 Task 19): acme/demo's list, epic and loose issues at
 * the fake GitHub (`fixtures/github-batches/`: #51 and #52, the epic #60 of #61 to #63, #70), the fake `claude`
 * answering from `fixtures/claude-batches/` (the default ratings; gh-51 held on a call, gh-52 and gh-61 a 25 s turn
 * to `READY:`, the others a long turn), the local host at {@link BATCHES_MACHINE_AGENTS} agents at once, and
 * acme/demo set up on {@link TEST_SETUP} with no reviewer (the Review step skipped) and one Check that logs each run
 * ({@link BATCHES_CHECK_LOG}), this node by its path as {@link devServerIn} has it.
 */
const batches = Object.assign(
  (ctx) => {
    mkdirSync(ctx.dir, { recursive: true });
    const check = join(ctx.dir, "check.mjs");
    writeFileSync(check, BATCHES_CHECK);
    return {
      engineArgs: `--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost({ ...ctx, agentsAtOnce: BATCHES_MACHINE_AGENTS, buildsAtOnce: BATCHES_MACHINE_BUILDS }, { ...TEST_SETUP, checks: [`${process.execPath} ${check}`] }, { flows: NO_REVIEWERS_FLOWS }),
      env: { RUST_LOG: "jarvis_engine=info" },
      claudeFolder: "claude-batches",
    };
  },
  { githubFolder: "github-batches" },
);

/**
 * The bounded-resources check (`specs/acceptance-resources.e2e.mjs`, plan Task 17, on demand): the batches board
 * (`fixtures/github-batches/`), the fake `claude` answering from `fixtures/claude-resources/` (each Worker a 3 s turn to
 * `READY:`), and the batches spec's machine and setup: three agents at once, eight builds, no reviewer, one Check.
 */
const acceptanceResources = Object.assign((ctx) => ({ ...batches(ctx), claudeFolder: "claude-resources" }), { githubFolder: "github-batches" });

/** The id of the Item of `items` (the store's `hud.items`) that the ref `owner/name#n` names, or null. */
export function itemOfRef(items, ref) {
  const at = ref.indexOf("#");
  const repo = ref.slice(0, at).toLowerCase();
  const n = Number(ref.slice(at + 1));
  return Object.entries(items ?? {}).find(([, item]) => item?.repo?.toLowerCase() === repo && item.n === n)?.[0] ?? null;
}

/** Whether `path` is `root` or inside it (both absolute). */
function within(path, root) {
  const rel = relative(root, path);
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
}

/** F2's store (user-flow P3 plan, progress.md): main's schema-7 store with a live Run past its gate, its temp paths written as `/data/…`. */
const SCHEMA_7_LIVE = fileURLToPath(new URL("../fixtures/stores/schema-7-live-run.json", import.meta.url));

/** The Worker F2's store holds on acme-demo-17, and its start as the old engine sent it (`worker::start_argv`). */
export const OLD_STORE_WORKER = "gh-17";
const OLD_STORE_START = ["--bg", "--name", OLD_STORE_WORKER, "--worktree", OLD_STORE_WORKER, "--model", "sonnet", "--effort", "medium", "--permission-mode", "auto"];

/**
 * F2's store with the session's paths: its local host's `claude`, `gh` and clone roots, and acme-demo-17's Worker the
 * session's own: the scenario starts it on the fake `claude` first, as the older engine started it (one `--bg` in the
 * fake's log, its row in the fake's agents list, its long turn from `fixtures/claude-batches/`), and the store names
 * that session, its try begun `at` (the fixture's day-old try would be past its time budget).
 */
function oldStore(text, { claudePath, ghPath, cloneRoots }, worker, at = new Date().toISOString()) {
  const store = JSON.parse(text);
  const [host] = store.hosts;
  host.settings = { ...host.settings, claudePath, ghPath, cloneRoots };
  const item = store.hud.items["acme-demo-17"];
  Object.assign(item.worker, { id: worker.id, sessionId: worker.sessionId });
  Object.assign(item.route, { tryBegan: at, tryClock: { workingMs: 0, since: at } });
  item.stepAt = at;
  return JSON.stringify(store);
}

/**
 * The old store's run (`specs/old-store.e2e.mjs`, user-flow P3 Task 19): the shared acme board, and F2's schema-7
 * store ({@link oldStore}) with a live Run whose answered gate left acme-api-5 out and whose Worker gh-17 works.
 */
function oldStoreRun(ctx) {
  const clone = realpathSync(join(ctx.repoRoots["acme/demo"], "demo"));
  const fixtures = fileURLToPath(new URL("../fixtures/claude-batches", import.meta.url));
  // The fake starts a Worker only in a trusted clone; `wdio.conf.mjs` writes the same trust after.
  writeFileSync(join(ctx.claudeConfig, ".claude.json"), JSON.stringify({ projects: { [clone]: { hasTrustDialogAccepted: true } } }));
  execFileSync(ctx.claudePath, OLD_STORE_START, {
    cwd: clone,
    input: "Work on acme/demo#17.",
    env: { ...process.env, CLAUDE_CONFIG_DIR: ctx.claudeConfig, FAKE_CLAUDE_FIXTURES: fixtures, FAKE_CLAUDE_LOG: ctx.claudeLog },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const rows = JSON.parse(readFileSync(join(ctx.claudeConfig, "fake-agents.json"), "utf8"));
  const worker = rows.find((row) => row.name === OLD_STORE_WORKER);
  return {
    engineArgs: `--github-url ${ctx.githubUrl}`,
    store: oldStore(readFileSync(SCHEMA_7_LIVE, "utf8"), ctx, worker),
    env: { RUST_LOG: "jarvis_engine=info" },
    claudeFolder: "claude-batches",
  };
}

/**
 * The file the flows scenario's clone of acme/demo commits on top of its first commit (`specs/flows.e2e.mjs`), and
 * pushes to its bare repository's `main`: the own command `test -e README.md` passes in a Worker's worktree, `test -e
 * NOPE` fails there.
 */
export const FLOWS_CLONE_FILES = { "README.md": "# demo\n" };

/** The dev server port of the flows scenario's acme/demo ({@link devServerIn}): Feature's QA asks, Quick fix's is off (Task 6 m6). */
export const FLOWS_DEV_PORT = 4400;

/**
 * User-flow P4 on the fakes (`specs/flows.e2e.mjs`, Task 19): the batches board (`fixtures/github-batches/`), acme/demo
 * confirmed on the test Setup with a dev server ({@link FLOWS_DEV_PORT}) and no `flows` doc, so every flow is the
 * built-in one (Feature's Review on, its one Claude reviewer); acme/demo's clone holds a README.md
 * (`FLOWS_CLONE_FILES`) on its `main` and its bare repository's. The fake Workers and the research session play
 * `fixtures/claude-flows/`; every rating is the fake's default (Quick fix, D4).
 */
const flowsRun = Object.assign(
  (ctx) => {
    const root = ctx.repoRoots?.["acme/demo"];
    if (root !== undefined) {
      const clone = join(root, "demo");
      commitFiles(clone, FLOWS_CLONE_FILES, "readme");
      execFileSync("git", ["push", "-q", "origin", "main"], { cwd: clone, stdio: "pipe" });
    }
    return {
      engineArgs: `--github-url ${ctx.githubUrl}`,
      store: storeWithLocalHost(ctx, { ...TEST_SETUP, devServer: devServerIn(ctx, FLOWS_DEV_PORT) }),
      env: { RUST_LOG: "jarvis_engine=info" },
      claudeFolder: "claude-flows",
    };
  },
  { githubFolder: "github-batches" },
);

const SCHEMA_8_FLOWS = fileURLToPath(new URL("../fixtures/stores/schema-8-flows.json", import.meta.url));

/** The Feature Item's Worker of `schema-8-flows.json` (acme-demo-17, at Implement) and the hand-off Item's cause Agent (acme-demo-20). */
export const OLD_STORE_P3_WORKER = "gh-17";
export const OLD_STORE_P3_CAUSE = "gh-20-cause";

/**
 * `schema-8-flows.json`'s text (a store P3's build left: a Setup that sets every moved row, a `repoSettings` doc that
 * sets every setting, a skill override, a Feature Item at Implement and a hand-off Item with its cause Agent) on this
 * machine: the local host's `claude`, `gh` and clone roots, and each live session the store names replaced by the one
 * the scenario started (`workers`, by Item), started now.
 */
export function oldStoreP3(text, { claudePath, ghPath, cloneRoots }, workers, at = new Date().toISOString()) {
  const store = JSON.parse(text);
  const [host] = store.hosts;
  host.settings = { ...host.settings, claudePath, ghPath, cloneRoots };
  for (const [id, worker] of Object.entries(workers)) {
    const item = store.hud.items[id];
    Object.assign(item.worker, { id: worker.id, sessionId: worker.sessionId });
    if (item.route) {
      Object.assign(item.route, { tryBegan: at, tryClock: { workingMs: 0, since: at } });
      item.stepAt = at;
    }
  }
  return JSON.stringify(store);
}

/**
 * User-flow P4's store migration in the app (`specs/old-store-p3.e2e.mjs`): `schema-8-flows.json` seeded, its two live
 * sessions started first as P3's engine started them (the Worker gh-17, the cause Agent gh-20-cause), so the engine opens
 * them as its own: the moved values go into one flows doc per repository, the Feature Item runs on, and the hand-off Item
 * is blocked "hand-off is now Research".
 */
function oldStoreP3Run(ctx) {
  const sessions = startOldStoreSessions(ctx);
  return {
    engineArgs: `--github-url ${ctx.githubUrl}`,
    store: oldStoreP3(readFileSync(SCHEMA_8_FLOWS, "utf8"), ctx, { "acme-demo-17": sessions[OLD_STORE_P3_WORKER], "acme-demo-20": sessions[OLD_STORE_P3_CAUSE] }),
    env: { RUST_LOG: "jarvis_engine=info" },
    claudeFolder: "claude-batches",
  };
}

/**
 * Starts the two live sessions an old store names (the Worker {@link OLD_STORE_P3_WORKER} and the cause Agent
 * {@link OLD_STORE_P3_CAUSE}) as an older engine started them, with the fake \`claude\` in acme/demo's clone; resolves
 * each by name to the fake's row (\`{id, sessionId, …}\`).
 */
function startOldStoreSessions(ctx) {
  const clone = realpathSync(join(ctx.repoRoots["acme/demo"], "demo"));
  const fixtures = fileURLToPath(new URL("../fixtures/claude-batches", import.meta.url));
  // The fake starts a Worker only in a trusted clone; `wdio.conf.mjs` writes the same trust after.
  writeFileSync(join(ctx.claudeConfig, ".claude.json"), JSON.stringify({ projects: { [clone]: { hasTrustDialogAccepted: true } } }));
  const env = { ...process.env, CLAUDE_CONFIG_DIR: ctx.claudeConfig, FAKE_CLAUDE_FIXTURES: fixtures, FAKE_CLAUDE_LOG: ctx.claudeLog };
  const start = (name, input) =>
    execFileSync(ctx.claudePath, ["--bg", "--name", name, "--worktree", name, "--model", "sonnet", "--effort", "medium", "--permission-mode", "auto"], {
      cwd: clone,
      input,
      env,
      stdio: ["pipe", "pipe", "inherit"],
    });
  start(OLD_STORE_P3_WORKER, "Work on acme/demo#17.");
  start(OLD_STORE_P3_CAUSE, "Find the cause of GitHub issue #20 in acme/demo.");
  const rows = JSON.parse(readFileSync(join(ctx.claudeConfig, "fake-agents.json"), "utf8"));
  return Object.fromEntries([OLD_STORE_P3_WORKER, OLD_STORE_P3_CAUSE].map((name) => [name, rows.find((each) => each.name === name)]));
}

/** The fixture `old-store-p4` opens: a store P4's build left (two hosts, the local one and a WSL distro, an open batch). */
const SCHEMA_9_P4 = fileURLToPath(new URL("../fixtures/stores/schema-9-p4.json", import.meta.url));

/** The two live sessions of `schema-9-p4.json`, as of `schema-8-flows.json`: the Feature Item's Worker and the Research Item's Agent. */
export const OLD_STORE_P4_WORKER = OLD_STORE_P3_WORKER;
export const OLD_STORE_P4_CAUSE = OLD_STORE_P3_CAUSE;

/**
 * `schema-9-p4.json`'s text on this machine, as {@link oldStoreP3} makes P3's: the local host's `claude`, `gh` and clone
 * roots, and each live session replaced by the one the scenario started. The WSL host stays as P4 left it.
 */
export const oldStoreP4 = oldStoreP3;

/**
 * A path where no `wsl.exe` is, for `--wsl-program`: this PC is WSL2, so the real one is on `PATH` (`/mnt/c/…`), and a
 * store with a WSL host, or a first launch's look at the distros, would boot the user's own distros.
 */
function noWsl(dir) {
  return join(dir, "no-wsl.exe");
}

/**
 * User-flow P5's store migration in the app (`specs/old-store-p4.e2e.mjs`, Task 17, Review Focus 4): `schema-9-p4.json`
 * seeded, its two live sessions started first as P4's engine started them (as {@link oldStoreP3Run} does), so the store
 * opens with no setup screens, its machines ticked, its repositories on all machines and its batch running on. Its WSL
 * host is listed and down: `--wsl-program` names no program. `start` starts the sessions (a test passes its own).
 */
export function oldStoreP4Run(ctx, start = startOldStoreSessions) {
  const sessions = start(ctx);
  return {
    engineArgs: `--github-url ${ctx.githubUrl} --wsl-program ${noWsl(ctx.dir)}`,
    store: oldStoreP4(readFileSync(SCHEMA_9_P4, "utf8"), ctx, { "acme-demo-17": sessions[OLD_STORE_P4_WORKER], "acme-demo-20": sessions[OLD_STORE_P4_CAUSE] }),
    env: { RUST_LOG: "jarvis_engine=info" },
    claudeFolder: "claude-batches",
  };
}

/** The mark that starts each line the real P5 try prints for the controller ({@link p5Marker}). */
export const P5_MARK = "JARVIS-P5";

/** Where the real P5 try's throwaway machines go: under `target/`, on disk (never /tmp, a small RAM tmpfs: Claude Code alone is 200 MB). */
export const P5_ROOTS = join(REPO, "target", "acceptance", "p5");

/**
 * The real P5 try's throwaway machine under `root`: `home` (the app's `HOME`), `ghConfig` (`GH_CONFIG_DIR`),
 * `claudeConfig` (`CLAUDE_CONFIG_DIR`), `bin` (first on `PATH`: an opener stub under each opener name, logging to
 * `opened`), `path` (the copies of `PATH`'s folders without `claude` and `gh`), `shell` (the login shell), `codeFile`
 * (where the controller writes the code Claude's sign-in page shows) and `wsl` (no `wsl.exe` there).
 */
export function p5Site(root) {
  return {
    root,
    home: join(root, "home"),
    ghConfig: join(root, "gh-config"),
    claudeConfig: join(root, "claude-config"),
    bin: join(root, "bin"),
    path: join(root, "path"),
    shell: join(root, "login-shell"),
    opened: join(root, "opened.log"),
    codeFile: join(root, "claude-code.txt"),
    wsl: join(root, "no-wsl.exe"),
  };
}

/**
 * The `p5` entry of `acceptance.local.json` in `dir` (the real P5 try, `specs/acceptance-p5.e2e.mjs`, whose head shows
 * its shape): `{repo}`, the test repository's `owner/name`. Throws when the file or the entry cannot be read.
 */
export function p5Config(dir = join(REPO, "e2e-app")) {
  const file = "acceptance.local.json";
  let config;
  try {
    config = JSON.parse(readFileSync(join(dir, file), "utf8"));
  } catch (error) {
    throw new Error(`the P5 try reads e2e-app/${file}'s "p5" entry (see the head of specs/acceptance-p5.e2e.mjs): ${error.message}`);
  }
  const entry = config.p5;
  if (entry === null || typeof entry !== "object") {
    throw new Error(`e2e-app/${file} has no "p5" entry (see the head of specs/acceptance-p5.e2e.mjs)`);
  }
  return { repo: entry.repo };
}

/**
 * Why the real P5 try must not run with `config` ({@link p5Config}) under the mode `mode`, or `null` when it may: it runs
 * only under `JARVIS_ACCEPTANCE=p5` (it installs and signs in the real tools), and `repo` is one `owner/name` of
 * GitHub's letters (no URL, no path, no leading `-`).
 */
export function p5Refusal(config, mode = ACCEPTANCE) {
  if (mode !== "p5") {
    return `the real P5 try runs only under JARVIS_ACCEPTANCE=p5 (it installs Claude Code and the GitHub CLI and signs both in), not ${JSON.stringify(mode ?? null)}`;
  }
  if (typeof config.repo !== "string" || !/^[A-Za-z0-9_][\w.-]*\/[A-Za-z0-9_][\w.-]*$/.test(config.repo) || config.repo.includes("..")) {
    return `the "p5" entry's repo is the test repository as owner/name, not ${JSON.stringify(config.repo ?? null)}`;
  }
  return null;
}

/**
 * The app's environment on the throwaway machine `site` ({@link p5Site}): its `HOME`, `GH_CONFIG_DIR` and
 * `CLAUDE_CONFIG_DIR` (each made, empty), a `PATH` of {@link toolFreePath} (no `claude` and no `gh`: Install must find
 * neither; `git` and the rest stay) after `site.bin`'s opener stubs (a sign-in's Open logs its address, opens nothing),
 * the plain login shell, no updater, and none of the {@link HARNESS_SECRETS}. Throws when the root is inside the real
 * home `realHome` (no throwaway machine), or when the `PATH` still reaches a `claude` or a `gh`.
 */
export function p5Env(site, { realPath = process.env.PATH ?? "", realHome = homedir() } = {}) {
  if (within(site.root, realHome) && !within(site.root, REPO)) {
    throw new Error(`the P5 try's root ${site.root} is inside the real HOME ${realHome}: it must be a throwaway machine under ${P5_ROOTS}`);
  }
  for (const folder of [site.home, site.ghConfig, site.claudeConfig, site.bin]) {
    mkdirSync(folder, { recursive: true });
  }
  for (const name of OPENER_NAMES) {
    writeFileSync(join(site.bin, name), openerStub(site.opened), { mode: 0o755 });
  }
  writeFileSync(site.shell, PLAIN_SHELL, { mode: 0o755 });
  const path = `${site.bin}${delimiter}${toolFreePath(site.path, realPath)}`;
  for (const tool of ["claude", "gh"]) {
    if (onPathOf(tool, path) !== null) {
      throw new Error(`the P5 try's PATH still reaches ${tool} at ${onPathOf(tool, path)}: Install would find it`);
    }
  }
  return {
    HOME: site.home,
    GH_CONFIG_DIR: site.ghConfig,
    CLAUDE_CONFIG_DIR: site.claudeConfig,
    PATH: path,
    SHELL: site.shell,
    BROWSER: join(site.bin, "xdg-open"),
    DISABLE_AUTOUPDATER: "1",
    RUST_LOG: "jarvis_engine=info",
    ...Object.fromEntries(HARNESS_SECRETS.map((name) => [name, undefined])),
  };
}

/**
 * The real P5 try (`specs/acceptance-p5.e2e.mjs`, `JARVIS_ACCEPTANCE=p5`): no store (the first launch), the real GitHub
 * and the real official installers (no `--github-url`, no `--install-base`), no WSL distro listed, on the throwaway
 * machine of {@link p5Env} under `root` (by default a new `run-<time>` folder under {@link P5_ROOTS}). `realTools: true`:
 * no network fence (the installers and the sign-ins need the network), and the log says so. Throws, so the app never
 * starts, when {@link p5Refusal} refuses.
 */
export function acceptanceP5(dir = join(REPO, "e2e-app"), { root = join(P5_ROOTS, `run-${new Date().toISOString().replace(/[:.]/g, "-")}`), mode = ACCEPTANCE } = {}) {
  const refusal = p5Refusal(p5Config(dir), mode);
  if (refusal !== null) {
    throw new Error(refusal);
  }
  const site = p5Site(root);
  return { engineArgs: `--wsl-program ${site.wsl}`, env: p5Env(site), realTools: true, root };
}

/** One line for the controller to relay: `JARVIS-P5 <kind> <key>=<value> …`; each value one word. */
export function p5Marker(kind, fields) {
  const words = Object.entries(fields).map(([key, value]) => {
    if (/\s/.test(String(value))) {
      throw new Error(`a ${P5_MARK} line is one line of words: ${key} holds a space or a line break`);
    }
    return `${key}=${value}`;
  });
  return [P5_MARK, kind, ...words].join(" ");
}

/** The code in the controller's code file `text` (its first line, trimmed), or null while there is none. */
export function claudeCodeOf(text) {
  const first = String(text ?? "").split("\n")[0].trim();
  return first === "" ? null : first;
}

/** The P5 try's record: one table row per check `{check, result, evidence}`, each PASS, FAIL or NOT PROVEN. */
export function p5Record(rows, { at = new Date().toISOString() } = {}) {
  const cell = (text) => String(text).replace(/\|/g, "\\|").replace(/\s*\n\s*/g, " ");
  for (const { result } of rows) {
    if (!["PASS", "FAIL", "NOT PROVEN"].includes(result)) {
      throw new Error(`a check's result is PASS, FAIL or NOT PROVEN, not ${JSON.stringify(result)}`);
    }
  }
  return [
    "# The P5 try (user-flow P5, plan Task 18 Step 4 (b))",
    "",
    `Written ${at}. Each check PASS, FAIL or NOT PROVEN with its evidence.`,
    "",
    "| Check | Result | Evidence |",
    "| --- | --- | --- |",
    ...rows.map(({ check, result, evidence }) => `| ${cell(check)} | ${result} | ${cell(evidence)} |`),
    "",
  ].join("\n");
}

/** The GitHub login the first-launch machine's stub `gh` signs in as. */
export const FIRST_LAUNCH_LOGIN = "tester";

/**
 * The first-launch machine's folders under the scenario's `dir`: `home` (the app's `HOME`: no `claude`, no `.gitconfig`,
 * an ssh config with {@link SSH_ALIAS}), `bin` (first on `PATH`: the stub `gh`, `gh`, and the stub `ssh`), `ghState`
 * (the stub's state: {@link approveSignIn} finishes its sign-in there), `ghConfig` (`GH_CONFIG_DIR`), `shell` (the login
 * shell), `path` (the tool-free copies of `PATH`'s folders), `origins` (the bare origin `acme/demo.git`, of `seed`'s
 * clone), `sshHomes` (each ssh alias's home: `<sshHomes>/<alias>`), `sshLog` (each stub ssh call), `opened` (each
 * address a browser opener was asked to open: {@link openedUrls}; `bin` holds an opener stub under each opener name,
 * and `BROWSER` names one).
 */
export function firstLaunchSite(dir) {
  const bin = join(dir, "bin");
  return {
    home: join(dir, "home"),
    bin,
    gh: join(bin, "gh"),
    ghState: join(dir, "gh-state"),
    ghConfig: join(dir, "gh-config"),
    shell: join(dir, "login-shell"),
    path: join(dir, "path"),
    origins: join(dir, "origins"),
    seed: join(dir, "seed"),
    sshHomes: join(dir, "ssh-homes"),
    sshLog: join(dir, "ssh.log"),
    opened: join(dir, "opened.log"),
  };
}

/**
 * User-flow P5's first launch (`specs/first-launch.e2e.mjs`, Task 17): an empty data folder (no store), so the HUD shows
 * the two setup screens; this machine is a temp `HOME` with no `claude` anywhere on its `PATH` and a stub `gh` that is
 * signed out ({@link ghStub}, signing in as {@link FIRST_LAUNCH_LOGIN}), and the installed fake `claude` signed out too; the ssh config lists {@link SSH_ALIAS}, the
 * second machine the spec leaves unticked (its home `<sshHomes>/acme-box`, through the stub ssh); every
 * `https://github.com/` address goes to the bare origins ({@link originEnv}: `acme/demo` has its one commit), and no
 * other transport is allowed. The real `claude` and `gh` cannot be reached: the `PATH` is {@link toolFreePath}'s, the login
 * shell adds nothing ({@link PLAIN_SHELL}), and the scenario refuses to start when either still resolves.
 *
 * `installer: true` on the function: `wdio.conf.mjs` starts `fake-installer` (its `claude` the fake `claude`, its `gh`
 * archive a stub `gh` that keeps its state in each machine's own home) and hands its base as `ctx.installerUrl`; the app
 * gets it as `JARVIS_E2E_INSTALLER_URL`, and the engine as `--install-base` (Task 3's option), so Install reaches only the fake.
 */
const firstLaunch = Object.assign(
  (ctx) => {
    if (!ctx.installerUrl) {
      throw new Error("the first-launch scenario needs the fake installer's base (ctx.installerUrl): it is marked installer");
    }
    const site = firstLaunchSite(ctx.dir);
    for (const folder of [site.bin, join(site.home, ".ssh"), site.sshHomes]) {
      mkdirSync(folder, { recursive: true });
    }
    writeFileSync(site.gh, ghStub({ login: FIRST_LAUNCH_LOGIN, signedIn: false, state: site.ghState }), { mode: 0o755 });
    writeFileSync(site.shell, PLAIN_SHELL, { mode: 0o755 });
    for (const name of OPENER_NAMES) {
      writeFileSync(join(site.bin, name), openerStub(site.opened), { mode: 0o755 });
    }
    writeFileSync(join(site.home, ".ssh", "config"), `Host ${SSH_ALIAS}\n  HostName 127.0.0.1\n`);
    const path = `${site.bin}${delimiter}${toolFreePath(site.path, process.env.PATH ?? "")}`;
    writeFileSync(
      join(site.bin, "ssh"),
      // The ssh machine keeps its own state: none of this machine's config folders reach it (each tool's falls back to its HOME).
      `#!/bin/sh\nexec env -u GH_CONFIG_DIR -u CLAUDE_CONFIG_DIR -u XDG_CONFIG_HOME PATH=${quoted(path)} SHELL=${quoted(site.shell)} STUB_SSH_HOME=${quoted(site.sshHomes)} STUB_SSH_LOG=${quoted(site.sshLog)} ${quoted(ctx.stubSsh)} "$@"\n`,
      { mode: 0o755 },
    );
    makeClone(join(site.seed, "demo"), "acme/demo", join(site.origins, "acme", "demo.git"));
    // The installed fake `claude` starts signed out (its `fake-signed-out` marker), so the spec signs it in from the HUD
    // (final review C1); its sign-in removes the marker.
    mkdirSync(ctx.claudeConfig, { recursive: true });
    writeFileSync(join(ctx.claudeConfig, "fake-signed-out"), "");
    // Fail closed: the session never starts on a PATH where the user's own tools or browser still resolve.
    if (onPathOf("claude", path) !== null || onPathOf("gh", path) !== site.gh) {
      throw new Error(`the first-launch PATH still reaches a real tool: claude ${onPathOf("claude", path)}, gh ${onPathOf("gh", path)}`);
    }
    refuseRealTools(path);
    return {
      // The debug shell adds `--dev`, which `--install-base` needs (Task 3): Install downloads from the fake installer only.
      engineArgs: `--github-url ${ctx.githubUrl} --wsl-program ${noWsl(ctx.dir)} --install-base ${ctx.installerUrl}`,
      env: {
        HOME: site.home,
        SHELL: site.shell,
        PATH: path,
        GH_CONFIG_DIR: site.ghConfig,
        GH_STUB_LOGIN: FIRST_LAUNCH_LOGIN,
        BROWSER: join(site.bin, "xdg-open"),
        ...originEnv(site.origins),
        JARVIS_E2E_INSTALLER_URL: ctx.installerUrl,
        RUST_LOG: "jarvis_engine=info",
      },
    };
  },
  { installer: true },
);

/**
 * Per spec file (its name without `.e2e.mjs`):
 * - `engineArgs`: the debug-only `JARVIS_ENGINE_ARGS` the shell passes to the engine, after the
 *   `--dev` a debug shell always adds (so `--github-url` and `--write-guard` need no `--dev` here);
 * - `store`: bytes written to `store.json` in the app data folder before the app starts.
 * - `env` (optional): more environment for the app, such as `RUST_LOG` for the engine's log.
 * - `untrusted` (optional): the repositories whose clone the session's `.claude.json` does not
 *   trust ({@link trustedRepos}); by default it trusts every clone.
 * - `workerFixtures` (optional): the `fixtures/` folder whose `workers/` the fake Workers play
 *   ({@link claudeFixtures}); by default `fixtures/claude`'s fast set.
 * - `claudeFolder` (optional): the `fixtures/` folder the fake `claude` answers from whole,
 *   ratings and Workers ({@link claudeFixtures}); never beside `workerFixtures`.
 * - `githubFolder` (optional): the `fixtures/` folder the fake GitHub serves ({@link githubFixtures});
 *   by default `fixtures/github`. A function scenario carries it on the function itself.
 * - `proxyUpstream` (optional, on the function as `githubFolder`): the session's fake GitHub's URL to
 *   the reviewer proxy's upstream; `wdio.conf.mjs` then starts `reviewer-proxy.mjs` and adds its URL
 *   to `ctx` as `proxyUrl` ({@link mergeUpstream}).
 *
 * A scenario may be a function of what exists only at session start (`wdio.conf.mjs`):
 * `(ctx) => ({ engineArgs, store, env })`, where `ctx` is `{ githubUrl, claudePath, ghPath, cloneRoots,
 * repoRoots, dir, stubSsh, engine, claudeConfig, claudeLog }`: the fake GitHub's URL, the fake `claude`
 * (`target/debug/fake-claude`, answering from `fixtures/claude/`), the stub `gh` (logged in as acme-demo), the
 * temp clone roots and each repository's, a folder of the scenario's own, the stub `ssh`, the engine the app
 * runs, and the app's `claude` config folder (made, empty) and the fake `claude`'s log.
 */
/**
 * The step of the debug shell's sequence in the `motion` scenario (`JARVIS_SEQUENCE_STEP_MS`, read by
 * `dev_play_sequence` only; the tray keeps 2.5 s), so its eight steps play in about 8 s. A second at least: on a
 * loaded runner the HUD can render later than a step lands, and React then renders the steps that piled up as one,
 * so a 400 ms step lost a cell look the spec waits for (QA and the second PR · CI, 2026-12-02).
 */
export const MOTION_STEP_MS = 1000;

export const SCENARIOS = {
  seeded: seededRun,
  restarts: seededRun,
  "reload-restarting": seededRun,
  shutdown: seededRun,
  "out-of-date": { engineArgs: "--protocol 1" },
  "corrupt-store": { engineArgs: "", store: CORRUPT_STORE },
  // No Run: the debug shell's sequence (`fixtures/sequences/motion.json`) seeds its state and plays it, short steps.
  motion: (ctx) => ({ engineArgs: "", store: storeWithLocalHost(ctx), env: { JARVIS_SEQUENCE_STEP_MS: String(MOTION_STEP_MS) } }),
  // The improvements on WebKitGTK (phase 3c, Task 10): the seeded working state (its QA card, its
  // cards' paperclips, the add dialog) and the debug shell's `dev.apply` for more Items.
  improvements: seededRun,
  board: acmeBoard,
  // A whole batch on the same board, up to the gate's answer.
  run: acmeBoard,
  // Yes to a Worker on the same board: acme/demo's trust asked, the slow Workers, a relaunch.
  workers,
  // The real Agents' try, on demand (`JARVIS_ACCEPTANCE=agents`): the guard off only for a writable entry.
  "acceptance-agents": () => acceptanceAgents(),
  // Plan 2C's Agents on the fakes: the hand-off and design Agents, the On Hold proposals (Done-when 7).
  agents: agentsBoard({ guard: false }),
  // The same board under the write guard: the proposal's Yes writes only "would …" lines.
  "agents-guard": agentsBoard({ guard: true }),
  // Plan 3A on the fakes: the gates before the Yes, a review fix round, the merge, the missing-approvals ask, a draft, an umbrella.
  prs,
  // The same board under the write guard: past the gate each Worker step and write is a "would …" line, nothing starts or lands.
  "prs-guard": prsBoard({ guard: true }),
  // The planner, its reviewer's approve, revise and doubt, and Plan first off (rater plan Task 13).
  planner: raterBoard("planner"),
  // The routing on the fakes: the start cells, an escalation, the ceiling card, the window card (rater plan Task 13).
  routing: raterBoard("routing"),
  // The same board, unguarded: a repository's settings from the HUD, a gate's plan under them, a row left out.
  "repo-settings": prs,
  // The acme board at its gate: Settings' Apply, Undo and a refused cap against the real engine, the Remote HUD on a free port, Save a copy.
  "settings-apply": acmeBoard,
  // Remote Part A: an ssh host added through its test, a Worker there, a cut link, the QA tunnel and a QA address.
  "ssh-host": sshHost,
  // The merge try (Plan 3C, U15 step 3, Ruling 3C-P1): the test project or the fakes (`ACCEPTANCE`), at the reviewer proxy; the guard off only for an entry no refusal stops.
  "acceptance-merge": Object.assign((ctx) => acceptanceMerge(ACCEPTANCE, ctx), { githubFolder: "github-prs", proxyUpstream: (fakeUrl) => mergeUpstream(ACCEPTANCE, fakeUrl) }),
  // User-flow P1: a repository's setup card, HELD · SETUP, Looks right, a check's fix round, the engine's push and PR.
  setup,
  // User-flow P2: the plan card before any Worker, two held calls (an Allow, Always allow), the Review step's fix round, the PR.
  "plan-review-permission": planReviewPermission,
  // The ssh try (Remote Part A Task 9): the container of ci/ssh-host/ or the stub ssh (`ACCEPTANCE`); the guard off only for a writable entry.
  "acceptance-ssh": (ctx) => acceptanceSsh(ACCEPTANCE, ctx),
  // The real P5 try, on demand (`JARVIS_ACCEPTANCE=p5`): the first launch on a throwaway machine, the real installers
  // and sign-ins, the test repository cloned and its setup card; it refuses to start under any other mode.
  "acceptance-p5": () => {
    const made = acceptanceP5();
    // The spec runs in this worker process and finds the throwaway machine here.
    process.env.JARVIS_P5_ROOT = made.root;
    return made;
  },
  // User-flow P3: a list batch, an epic batch and held loose work at once, the agents at once, Pause and Resume, a merge to the batch's report.
  batches,
  // Bounded resources (Task 17), on demand (`JARVIS_ACCEPTANCE=resources`): six Items to their ends, then nothing left.
  "acceptance-resources": acceptanceResources,
  // User-flow P3: a schema-7 store with a live Run opens as batch `run`, its Worker kept, its left-out row still out.
  "old-store": oldStoreRun,
  // User-flow P4: Review off and an own command in Feature, the Preview, a failing own step that stops the PR, RETRY on
  // the flow read again, Quick task, Research's REPORT card, and a flow file from a second clone offered by its card.
  flows: flowsRun,
  // User-flow P4: a schema-8 store (P3's) opens with each moved value in the Flows tab, its Feature Item running on, its
  // hand-off Item blocked "hand-off is now Research".
  "old-store-p3": oldStoreP3Run,
  // User-flow P5: an empty data folder on a machine with no claude and a signed-out gh: the two setup screens, Install,
  // Sign in, the unticked ssh alias, a repository tied and cloned from its bare origin (Task 17).
  "first-launch": firstLaunch,
  // User-flow P5: a schema-9 store (P4's) opens with no setup screens, its machines ticked, its batch running on.
  "old-store-p4": oldStoreP4Run,
};
