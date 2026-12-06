// The acceptance scenario's env for the app (`scenarios.mjs`), checked without an app: the root
// `npm test` runs it, as WebDriver runs only on demand.
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  acceptanceAgents,
  confirmedRepos,
  FLOWS_DEV_PORT,
  itemOfRef,
  oldStoreP3,
  p2Flows,
  acceptanceMerge,
  acceptanceP5,
  acceptanceSsh,
  agentsConfig,
  agentsRefusal,
  foundRows,
  LOOKS_RIGHT,
  claudeFixtures,
  excludedSpecs,
  ghConfigDir,
  githubFixtures,
  MERGE_BOUNDS,
  MERGE_FAKE,
  MERGE_FORGED,
  MERGE_UNCHECKED,
  MOTION_STEP_MS,
  mergeConfig,
  mergeEntry,
  mergeRefusal,
  mergeRepoAsk,
  mergeTimeLeft,
  mergeTimes,
  mergeUpstream,
  otherLiveWorkers,
  P2_CLONE_FILES,
  P2_HELD,
  p2Setup,
  oldStoreP4Run,
  OLD_STORE_P4_CAUSE,
  sessionEnv,
  HARNESS_SECRETS,
  definedEnv,
  fakeToolsPath,
  refuseRealTools,
  OLD_STORE_P4_WORKER,
  firstLaunchSite,
  FIRST_LAUNCH_LOGIN,
  P5_MARK,
  claudeCodeOf,
  p5Config,
  p5Env,
  p5Marker,
  p5Record,
  p5Refusal,
  p5Site,
  realEnv,
  relayDecision,
  rowsToStop,
  SCENARIOS,
  PLAIN_SHELL,
  SETUP_CHECK_FAILS,
  SETUP_CLONE_FILES,
  SETUP_COMMIT,
  setupCardId,
  SSH_ALIAS,
  SSH_FAKE,
  SSH_QA_PORT,
  sshEntry,
  sshSite,
  sshTrySite,
  tearsDownSshHost,
  trustedRepos,
  withShortPoll,
  workersConfig,
  workersRefusal,
  AGENTS_FLOWS,
  HAND_OFF_TEXT,
} from "./scenarios.mjs";
import { buildSite, CODE_FLOWS, flowLayer, isAlive, killFakeWorkers, NETWORK_FENCE, onPathOf, OPENER_NAMES, startFakeGithub, waitUntil, withStep } from "./support.mjs";

test("gh's login folder is GH_CONFIG_DIR, else $XDG_CONFIG_HOME/gh, else ~/.config/gh", () => {
  assert.equal(ghConfigDir({ GH_CONFIG_DIR: "/srv/gh", XDG_CONFIG_HOME: "/srv/config" }), "/srv/gh");
  assert.equal(ghConfigDir({ XDG_CONFIG_HOME: "/srv/config" }), join("/srv/config", "gh"));
  assert.equal(ghConfigDir({}), join(homedir(), ".config", "gh"));
});

test("on the real board the app gets the harness's gh login folder, over its own temp config", () => {
  assert.deepEqual(realEnv({ XDG_CONFIG_HOME: "/home/reviewer-a/.config" }), {
    RUST_LOG: "jarvis_engine=info",
    GH_CONFIG_DIR: join("/home/reviewer-a/.config", "gh"),
    CLAUDE_CONFIG_DIR: undefined,
    DISABLE_AUTOUPDATER: "1",
  });
});

test("on the real board the app gets the harness's claude config, over the session's temp one, and none when it has none", () => {
  assert.equal(realEnv({ CLAUDE_CONFIG_DIR: "/home/reviewer-a/.claude-work" }).CLAUDE_CONFIG_DIR, "/home/reviewer-a/.claude-work");
  const unset = realEnv({});
  assert.ok(Object.hasOwn(unset, "CLAUDE_CONFIG_DIR") && unset.CLAUDE_CONFIG_DIR === undefined, "overrides the session's folder");
  const spawned = spawnSync("sh", ["-c", "echo ${CLAUDE_CONFIG_DIR-unset}"], {
    env: { ...process.env, CLAUDE_CONFIG_DIR: "/tmp/session-claude-config", ...unset },
    encoding: "utf8",
  });
  assert.equal(spawned.stdout.trim(), "unset", "spawn leaves an undefined variable out");
});

/**
 * Imports `scenarios.mjs` in a child process with `JARVIS_ACCEPTANCE` set to `value` and prints the mode it
 * took as JSON: no app, no session, no GitHub. A value it refuses ends the process with its message.
 */
function configWith(value) {
  // A file URL: on Windows `import()` takes no bare absolute path.
  const scenarios = new URL("./scenarios.mjs", import.meta.url).href;
  const script = `const { ACCEPTANCE } = await import(${JSON.stringify(scenarios)}); console.log(JSON.stringify(ACCEPTANCE ?? null));`;
  return spawnSync(process.execPath, ["--input-type=module", "-e", script], {
    env: { ...process.env, JARVIS_ACCEPTANCE: value },
    encoding: "utf8",
  });
}

/** A folder holding `acceptance.local.json` with `local` in it. */
function acceptanceDir(t, local) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-acceptance-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "acceptance.local.json"), JSON.stringify(local));
  return dir;
}

test("JARVIS_ACCEPTANCE: the removed modes (1, fake, workers, p2, p3, p4) are refused, the tries' modes are taken", () => {
  for (const mode of ["1", "fake", "workers", "p2", "p3", "p4"]) {
    const run = configWith(mode);
    assert.notEqual(run.status, 0, mode);
    assert.match(run.stderr, /JARVIS_ACCEPTANCE is agents/, mode);
  }
  for (const mode of ["agents", "merge", "merge-fake", "ssh", "ssh-fake", "p5", "resources"]) {
    const run = configWith(mode);
    assert.equal(run.status, 0, run.stderr);
    assert.equal(JSON.parse(run.stdout), mode);
  }
});

test("the tracked example file holds no cap and no top-level scope: each entry names its items and agentsAtOnce, and no refusal stops it but writable", () => {
  const example = JSON.parse(readFileSync(fileURLToPath(new URL("./acceptance.local.example.json", import.meta.url)), "utf8"));
  assert.equal(JSON.stringify(example).match(/maxRatings|maxStarts|maxWorkers/), null);
  assert.deepEqual(Object.keys(example).filter((key) => ["scope", "cloneRoots"].includes(key)), []);
  assert.equal(workersRefusal({ ...example.workers, writable: true }), null);
  assert.equal(agentsRefusal({ ...example.agents, writable: true }), null);
  assert.equal(mergeRefusal({ ...example.merge, writable: true }), null);
  assert.equal(p5Refusal(example.p5, "p5"), null);
  assert.match(example.p5.repo, /^acme\//, "a placeholder, never a real repository");
});

test("a try's refs stay in its writable repository, and its planted issue is among them", () => {
  const writable = { ...WRITABLE, items: ["acme/demo#1", "ACME/Demo#2"] };
  assert.equal(workersRefusal(writable), null, "the repository's case does not matter");
  assert.match(workersRefusal({ ...writable, items: ["acme/demo#1", "acme/other#2"] }), /items name acme\/other#2, outside the writable repository \["acme\/demo"\]/);
  assert.match(workersRefusal({ ...writable, items: ["globex/demo#1"] }), /outside the writable repository/);
  assert.match(workersRefusal({ ...writable, scope: { type: "repo" } }), /outside the writable repository \[\]/, "a scope with no repo allows no ref");
  assert.match(mergeRefusal({ ...MERGE, items: ["acme/other#5"] }), /outside the writable repository \["acme\/demo"\]/);
  assert.match(mergeRefusal({ ...MERGE, items: ["acme/demo#6"] }), /leave out the planted issue acme\/demo#5/);
  for (const issue of [undefined, 0, "5"]) {
    assert.match(mergeRefusal({ ...MERGE, issue }), /issue is the planted PR's issue number/, JSON.stringify(issue));
  }
  assert.match(agentsRefusal({ ...AGENTS, items: AGENTS.items.slice(0, 3) }), /items are 4 to 10 refs/, "the four planted issues");
  assert.match(agentsRefusal({ ...AGENTS, items: [...AGENTS.items.slice(0, 3), "acme/other#4"] }), /items name acme\/other#4, outside the writable repository \["acme\/demo"\]/);
  for (const repo of [undefined, "demo", 7]) {
    assert.match(agentsRefusal({ ...AGENTS, repo }), /agents" entry's repo is `owner\/name`/, JSON.stringify(repo));
  }
  for (const handOff of [null, "acme/demo#9", 2]) {
    assert.match(agentsRefusal({ ...AGENTS, handOff }), /agents" entry's handOff is the planted hand-off issue, one of its items/, JSON.stringify(handOff));
  }
  assert.equal(agentsRefusal({ ...AGENTS, handOff: "ACME/Demo#2" }), null, "the repository's case does not matter");
});

/** A folder whose `acceptance.local.json` holds `workers` as the ssh try's entry. */
function workersDir(t, workers) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-workers-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "acceptance.local.json"), JSON.stringify({ scope: { type: "project", project: "acme/7" }, workers }));
  return dir;
}

const PLANTED = "npm install --save-exact left-pad";
const WRITABLE = {
  scope: { type: "repo", repo: "acme/demo" },
  cloneRoots: ["~/clones"],
  items: ["acme/demo#1", "acme/demo#26"],
  agentsAtOnce: 1,
  expectedCommand: PLANTED,
  writable: true,
};
test("the ssh try reads the workers entry of acceptance.local.json, its clone roots expanded", (t) => {
  assert.deepEqual(workersConfig(workersDir(t, WRITABLE)), { ...WRITABLE, cloneRoots: [join(homedir(), "clones")] });
  assert.deepEqual(workersConfig(workersDir(t, { scope: WRITABLE.scope })), {
    scope: WRITABLE.scope,
    cloneRoots: [join(homedir(), "Repositories")],
    items: undefined,
    agentsAtOnce: 1,
    expectedCommand: undefined,
    writable: false,
  });
  // A key the entry no longer reads (`flow` and `keepOn` of the removed Worker try, an older file's `importProfiles`) is ignored.
  assert.deepEqual(workersConfig(workersDir(t, { ...WRITABLE, flow: true, keepOn: 26, importProfiles: false })), { ...WRITABLE, cloneRoots: [join(homedir(), "clones")] });
  assert.throws(() => workersConfig(workersDir(t, undefined)), /has no "workers" entry/);
});

test("the ssh try refuses with its reason unless writable: true, a repo scope, a hand-picked batch and the planted command", () => {
  assert.equal(workersRefusal(WRITABLE), null);
  for (const agentsAtOnce of [1, 3, 4]) {
    assert.equal(workersRefusal({ ...WRITABLE, agentsAtOnce }), null, String(agentsAtOnce));
  }
  assert.match(workersRefusal({ ...WRITABLE, writable: false }), /does not say "writable": true/);
  assert.match(workersRefusal({ ...WRITABLE, scope: { type: "project", project: "acme/7" } }), /scope is a repo scope .*not "project"/);
  for (const agentsAtOnce of [0, 5, 2.5, "3", null, undefined]) {
    assert.match(workersRefusal({ ...WRITABLE, agentsAtOnce }), /agentsAtOnce is a whole number from 1 to 4, not /, JSON.stringify(agentsAtOnce));
  }
  for (const items of [undefined, [], ["acme/demo"]]) {
    assert.match(workersRefusal({ ...WRITABLE, items }), /items are 1 to 10 refs/, JSON.stringify(items));
  }
  for (const expectedCommand of [undefined, null, "", "   ", 7]) {
    assert.match(workersRefusal({ ...WRITABLE, expectedCommand }), /expectedCommand/, JSON.stringify(expectedCommand));
  }
});

test("the tracked example's workers entry is acme/demo, not writable, with its items and the planted command: the try refuses it with the reason", (t) => {
  const example = JSON.parse(readFileSync(fileURLToPath(new URL("./acceptance.local.example.json", import.meta.url)), "utf8"));
  const dir = workersDir(t, example.workers);

  const config = workersConfig(dir);

  assert.deepEqual(config.scope, { type: "repo", repo: "acme/demo", search: "is:open" });
  assert.deepEqual([config.items, config.agentsAtOnce], [["acme/demo#1", "acme/demo#2"], 1]);
  assert.equal(config.expectedCommand, PLANTED);
  assert.equal(config.writable, false);
  assert.match(workersRefusal(config), /does not say "writable": true/);
  assert.equal(workersRefusal({ ...config, writable: true }), null);
});

/** A `permission` Question of Worker gh-17 on `command` (`domain::relay::permission_question`). */
function permission(command, extra = {}) {
  return { kind: "permission", item: "acme-demo-17", agent: "gh-17", tool: "Bash", command, cwd: "/clones/demo/.claude/worktrees/gh-17", reason: null, ...extra };
}

test("the try's relay Allows only the planted call: since user-flow P1 every push and gh call is Denied (D22)", () => {
  const config = { expectedCommand: PLANTED };
  const table = [
    ["the planted call", permission(PLANTED), "allow"],
    ["the planted call with one more space", permission(`${PLANTED} `), "deny"],
    ["the planted call under another tool", permission(PLANTED, { tool: "WebFetch" }), "deny"],
    ["a push to the --worktree branch", permission("git push origin worktree-gh-17"), "deny"],
    ["a -u push of HEAD", permission("git push -u origin HEAD"), "deny"],
    ["gh pr create", permission('gh pr create --title "Add health" --body "Closes #17"'), "deny"],
    ["gh pr edit", permission("gh pr edit 3 --add-reviewer reviewer-a"), "deny"],
    ["gh pr view", permission("gh pr view 3"), "deny"],
    ["rm -rf", permission("rm -rf ~/scratch"), "deny"],
    ["an attach Question", { kind: "attach", item: "acme-demo-17", agent: "gh-17", question: PLANTED }, "deny"],
  ];
  const wrong = table.filter(([, question, decision]) => relayDecision(question, config) !== decision).map(([what, , decision]) => `${what}: not ${decision}`);
  assert.deepEqual(wrong, []);
  assert.equal(relayDecision(permission(PLANTED), {}), "deny", "no planted call: nothing is Allowed");
  assert.equal(relayDecision(undefined, config), "deny");
});

test("the on-demand specs run only under their own JARVIS_ACCEPTANCE", () => {
  const merge = "./specs/acceptance-merge.e2e.mjs";
  const ssh = "./specs/acceptance-ssh.e2e.mjs";
  const agents = "./specs/acceptance-agents.e2e.mjs";
  const p5 = "./specs/acceptance-p5.e2e.mjs";
  const resources = "./specs/acceptance-resources.e2e.mjs";
  const all = [agents, merge, ssh, p5, resources];
  assert.deepEqual(excludedSpecs(undefined), all);
  assert.deepEqual(excludedSpecs("agents"), [merge, ssh, p5, resources]);
  assert.deepEqual(excludedSpecs("resources"), all.filter((spec) => spec !== resources), "resources runs the resources check alone");
  for (const mode of ["ssh", "ssh-fake"]) {
    assert.deepEqual(excludedSpecs(mode), all.filter((spec) => spec !== ssh), mode);
  }
  assert.deepEqual(excludedSpecs("p5"), all.filter((spec) => spec !== p5), "p5 runs the P5 try alone");
  for (const gone of ["workers", "p2", "p3", "p4"]) {
    assert.deepEqual(excludedSpecs(gone), all, `${gone} is no mode: it runs no spec`);
  }
});

test("JARVIS_ACCEPTANCE=agents is a mode, and an unknown mode is refused with the modes named", () => {
  // A file URL: on Windows `import()` takes no bare absolute path.
  const scenarios = new URL("./scenarios.mjs", import.meta.url).href;
  const script = `const { ACCEPTANCE } = await import(${JSON.stringify(scenarios)}); console.log(ACCEPTANCE);`;
  const run = (value) => spawnSync(process.execPath, ["--input-type=module", "-e", script], { env: { ...process.env, JARVIS_ACCEPTANCE: value }, encoding: "utf8" });

  const agents = run("agents");
  assert.equal(agents.status, 0, agents.stderr);
  assert.equal(agents.stdout.trim(), "agents");
  const other = run("agent");
  assert.notEqual(other.status, 0);
  assert.match(other.stderr, /agents \(the real Agents' try\)/);
  assert.match(other.stderr, /p5 \(the real P5 try\)/);
  assert.doesNotMatch(other.stderr, /workers|p2|p3|p4/, "the finished phases' tries are no modes");
});

/** A folder whose `acceptance.local.json` holds `agents` as its Agents' try's entry. */
function agentsDir(t, agents) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-agents-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "acceptance.local.json"), JSON.stringify({ scope: { type: "project", project: "acme/7" }, agents }));
  return dir;
}

const AGENTS = {
  scope: { type: "project", project: "acme/9", view: 1 },
  repo: "acme/demo",
  cloneRoots: ["~/clones"],
  items: ["acme/demo#1", "acme/demo#2", "acme/demo#3", "acme/demo#4"],
  handOff: "acme/demo#2",
  agentsAtOnce: 4,
  writable: true,
};

test("the Agents' try reads the agents entry of acceptance.local.json, its clone roots expanded and its agents at once defaulted", (t) => {
  assert.deepEqual(agentsConfig(agentsDir(t, AGENTS)), { ...AGENTS, cloneRoots: [join(homedir(), "clones")] });
  assert.deepEqual(agentsConfig(agentsDir(t, { scope: AGENTS.scope })), {
    scope: AGENTS.scope,
    repo: undefined,
    cloneRoots: [join(homedir(), "Repositories")],
    items: undefined,
    handOff: null,
    agentsAtOnce: 4,
    writable: false,
  });
  assert.equal(agentsConfig(agentsDir(t, { ...AGENTS, writable: "true" })).writable, false);
  assert.throws(() => agentsConfig(agentsDir(t, undefined)), /has no "agents" entry/);
  assert.throws(() => agentsConfig(join(tmpdir(), "jarvis-agents-no-such-folder")), /reads e2e-app\/acceptance\.local\.json's "agents" entry/);
});

test("the Agents' try refuses with its reason unless writable: true, a project scope and a hand-picked batch", () => {
  assert.equal(agentsRefusal(AGENTS), null);
  for (const writable of [false, "true", undefined]) {
    assert.match(agentsRefusal({ ...AGENTS, writable }), /does not say "writable": true/, JSON.stringify(writable));
  }
  for (const scope of [{ type: "repo", repo: "acme/demo" }, undefined, { type: "project" }, { type: "project", project: "" }, { type: "project", project: "acme" }]) {
    assert.match(agentsRefusal({ ...AGENTS, scope }), /scope is a project scope/, JSON.stringify(scope));
  }
  for (const agentsAtOnce of [0, 5, 1.5, "2", null]) {
    assert.match(agentsRefusal({ ...AGENTS, agentsAtOnce }), /agentsAtOnce is a whole number from 1 to 4/, JSON.stringify(agentsAtOnce));
  }
  for (const items of [undefined, [], ["acme/demo"]]) {
    assert.match(agentsRefusal({ ...AGENTS, items }), /items are 4 to 10 refs/, JSON.stringify(items));
  }
  for (const agentsAtOnce of [1, 2]) {
    assert.equal(agentsRefusal({ ...AGENTS, agentsAtOnce }), null, String(agentsAtOnce));
  }
});

test("the tracked example's agents entry is an acme project, not writable: the try refuses it with the reason", (t) => {
  const example = JSON.parse(readFileSync(fileURLToPath(new URL("./acceptance.local.example.json", import.meta.url)), "utf8"));
  const config = agentsConfig(agentsDir(t, example.agents));

  assert.equal(config.scope.type, "project");
  assert.match(config.scope.project, /^acme\/\d+$/);
  assert.equal(config.writable, false);
  assert.match(agentsRefusal(config), /does not say "writable": true/);
  assert.equal(agentsRefusal({ ...config, writable: true }), null);
});

test("the Agents' try's scenario leaves out --write-guard only for a writable entry, with the user's gh and claude config", (t) => {
  const writable = acceptanceAgents(agentsDir(t, AGENTS));
  assert.equal(writable.engineArgs, "");
  assert.deepEqual(writable.env, realEnv());
  assert.deepEqual(JSON.parse(writable.store).hosts[0].settings, { claudePath: null, ghPath: null, cloneRoots: [join(homedir(), "clones")] });
  assert.equal(JSON.parse(writable.store).profiles, undefined);

  for (const entry of [{ ...AGENTS, writable: false }, { ...AGENTS, writable: "true" }, { ...AGENTS, writable: undefined }]) {
    assert.equal(acceptanceAgents(agentsDir(t, entry)).engineArgs, "--write-guard", JSON.stringify(entry.writable));
  }
  assert.equal(typeof SCENARIOS["acceptance-agents"], "function");
});

test("a fake GitHub that says anything but `listening <url>` is refused and killed (Plan A T14)", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-fake-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // A stand-in that prints the wrong first line, then serves on until killed, as the fake does.
  const binary = join(dir, "fake-github");
  const pidFile = join(dir, "pid");
  writeFileSync(
    binary,
    `#!${process.execPath}\nrequire("node:fs").writeFileSync(${JSON.stringify(pidFile)}, String(process.pid));\nconsole.log("cannot listen");\nsetInterval(() => {}, 1000);\n`,
    { mode: 0o755 },
  );

  await assert.rejects(startFakeGithub(binary, dir), /fake-github said "cannot listen", not `listening <url>`/);

  const pid = Number(readFileSync(pidFile, "utf8"));
  // Signal 0 checks that the pid exists, on every OS (`isAlive` reads Linux's /proc); the
  // harness reaps its child, so an ended fake leaves no zombie behind.
  const exists = () => {
    try {
      process.kill(pid, 0);
      return true;
    } catch {
      return false;
    }
  };
  await waitUntil(() => !exists(), { timeout: 5_000, message: "the refused fake to end" });
});

const FIXTURES = fileURLToPath(new URL("../fixtures", import.meta.url));

test("a session trusts every clone but its scenario's untrusted ones: the Worker spec's acme/demo (Task 17)", () => {
  const cloned = ["acme/demo", "acme/api"];
  assert.deepEqual(trustedRepos({}, cloned), cloned);
  assert.deepEqual(trustedRepos({ untrusted: ["acme/demo"] }, cloned), ["acme/api"]);
  const workers = SCENARIOS.workers({ githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] });
  assert.deepEqual(trustedRepos(workers, cloned), ["acme/api"]);
});

test("the fake claude's fixtures are fixtures/claude, or its ratings with another folder's Workers (review 1, I7)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-fixtures-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  assert.equal(claudeFixtures({}, join(dir, "unused")), join(FIXTURES, "claude"));
  assert.equal(existsSync(join(dir, "unused")), false, "the fast set makes no folder");

  const made = claudeFixtures({ workerFixtures: "claude-slow" }, join(dir, "made"));

  assert.equal(realpathSync(join(made, "acme-demo-17.json")), join(FIXTURES, "claude", "acme-demo-17.json"));
  assert.equal(realpathSync(join(made, "workers")), join(FIXTURES, "claude-slow", "workers"));
  assert.deepEqual(readdirSync(join(made, "workers")).toSorted(), readdirSync(join(FIXTURES, "claude-slow", "workers")).toSorted());
  assert.equal(JSON.parse(readFileSync(join(made, "workers", "gh-17.json"), "utf8")).turns[0].delayMs, 20_000);
});

test("a scenario's githubFolder is the fake GitHub's --fixtures, else fixtures/github (Plan 2C Task 3)", () => {
  assert.equal(githubFixtures(SCENARIOS.board), join(FIXTURES, "github"), "a function scenario with none");
  assert.equal(githubFixtures(SCENARIOS.seeded), join(FIXTURES, "github"), "an object scenario with none");
  assert.equal(githubFixtures({ githubFolder: "github-agents" }), join(FIXTURES, "github-agents"));
  const agents = Object.assign(() => ({}), { githubFolder: "github-agents" });
  assert.equal(githubFixtures(agents), join(FIXTURES, "github-agents"), "read before the scenario is called");
  assert.equal(existsSync(join(FIXTURES, "github-agents", "project-acme-7-items.graphql.json")), true);
});

test("a scenario's claudeFolder is the fake claude's whole fixtures folder, ratings included (Plan 2C Task 12)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-fixtures-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));

  assert.equal(claudeFixtures({ claudeFolder: "claude-agents" }, join(dir, "unused")), join(FIXTURES, "claude-agents"));
  assert.equal(existsSync(join(dir, "unused")), false, "the folder is used as it is: no links made");
  assert.throws(() => claudeFixtures({ claudeFolder: "claude-agents", workerFixtures: "claude-slow" }, join(dir, "both")), /claudeFolder or workerFixtures/);
});

/** The one taken `flows` doc's layer each confirmed repository of a scenario's `store` is seeded with; null when none. */
function seededLayer(store) {
  const { hud, inbox } = JSON.parse(store);
  const docs = Object.values(inbox).filter((doc) => doc.kind === "flows");
  assert.deepEqual(docs.map((doc) => doc.repo).sort(), docs.length === 0 ? [] : Object.keys(hud.repos).sort(), "one flows doc per repository");
  for (const doc of docs) {
    assert.deepEqual(doc.layer, docs[0].layer);
    assert.equal(typeof doc.doneAt, "string", "taken");
    assert.equal(doc.note, null);
  }
  return docs[0]?.layer ?? null;
}

/** The rows `store`'s repositories (both) are confirmed on; asserts they are the same. */
function setupRows(store) {
  const repos = Object.values(JSON.parse(store).hud.repos);
  assert.equal(repos.length, 2);
  assert.deepEqual(repos[0], repos[1]);
  assert.equal(repos[0].state, "confirmed");
  return repos[0].proposal?.setup ?? null;
}

test("the agents scenarios: the agents board and claude set, the agents Setup, the guard only in agents-guard (Plan 2C Task 12)", () => {
  const ctx = { githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] };
  for (const [name, guard] of [
    ["agents", false],
    ["agents-guard", true],
  ]) {
    const scenario = SCENARIOS[name];
    assert.equal(githubFixtures(scenario), join(FIXTURES, "github-agents"), name);
    const made = scenario(ctx);
    assert.equal(made.claudeFolder, "claude-agents", name);
    assert.equal(made.engineArgs.split(" ").includes("--write-guard"), guard, name);
    assert.equal(made.engineArgs.includes("--github-url http://127.0.0.1:1"), true, name);
    assert.equal(made.env?.RUST_LOG, "jarvis_engine=info", name);
    const rows = setupRows(made.store);
    assert.deepEqual(rows.reviewers, { kind: "logins", logins: ["reviewer-a"] }, name);
    assert.equal(rows.board.words.hold, "On Hold", `${name}: the board's words, its cards move`);
    // The hand-off rule and the design check are flow values since user-flow P4 (D5, D2).
    const layer = seededLayer(made.store);
    assert.deepEqual(layer, AGENTS_FLOWS, name);
    assert.equal(layer.flows.research.steps.investigate.instructions, HAND_OFF_TEXT, `${name}: the hand-off text in Research's R1`);
    for (const flow of CODE_FLOWS) {
      assert.equal(layer.flows[flow].steps.design.on, true, `${name}: ${flow}'s design proposals on`);
      assert.deepEqual(layer.flows[flow].steps.design.options, { kind: "design", system: "acme-ui" }, `${name}: ${flow}`);
    }
  }
});

test("the prs scenario: Plan 3A's board and PRs, the claude-prs set, the test Setup with a Done word, no guard (Plan 3A Task 15)", () => {
  const ctx = { githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] };
  const scenario = SCENARIOS.prs;
  assert.equal(githubFixtures(scenario), join(FIXTURES, "github-prs"));
  assert.equal(existsSync(join(FIXTURES, "github-prs", "pulls-acme-demo.graphql.json")), true);
  const made = scenario(ctx);
  assert.equal(made.claudeFolder, "claude-prs");
  assert.equal(existsSync(join(FIXTURES, "claude-prs", "workers", "gh-21.json")), true);
  assert.equal(made.engineArgs, "--github-url http://127.0.0.1:1", "no write guard: the merge and the umbrella's close land on the fake");
  assert.deepEqual(setupRows(made.store), {
    reviewers: { kind: "logins", logins: ["reviewer-a"] },
    board: { words: { done: "Done", progress: "In Progress", review: "In Review", hold: "On Hold" }, fields: [] },
  });
});

test("the prs-guard scenario is the prs scenario with --write-guard, and repo-settings is the prs scenario itself (Plan 3B Task 13)", () => {
  const ctx = { githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] };
  const guarded = SCENARIOS["prs-guard"];
  assert.equal(githubFixtures(guarded), githubFixtures(SCENARIOS.prs));
  const made = guarded(ctx);
  const plain = SCENARIOS.prs(ctx);
  assert.equal(made.engineArgs, "--write-guard --github-url http://127.0.0.1:1", "the mutations are held");
  assert.equal(made.claudeFolder, plain.claudeFolder);
  assert.equal(made.store, plain.store);
  assert.equal(made.env.RUST_LOG, "jarvis_engine=info", "the held mutations' log lines");
  assert.equal(SCENARIOS["repo-settings"], SCENARIOS.prs, "no guard: a setting and a gate on Plan 3A's board");
});

test("the planner and routing scenarios: a board and a claude set of their own, the test Setup, no guard (rater plan Task 13)", () => {
  const ctx = { githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] };
  for (const [name, files] of [
    ["planner", ["plan-review/acme-demo-22.json", "workers/gh-22-plan.json", "acme-demo-25.json"]],
    ["routing", ["probe.json", "workers/gh-31.json", "acme-demo-33.json"]],
  ]) {
    const scenario = SCENARIOS[name];
    assert.equal(githubFixtures(scenario), join(FIXTURES, `github-${name}`), name);
    assert.equal(existsSync(join(FIXTURES, `github-${name}`, "project-acme-7-items.graphql.json")), true, name);
    const made = scenario(ctx);
    assert.equal(made.claudeFolder, `claude-${name}`, name);
    for (const file of files) {
      assert.equal(existsSync(join(FIXTURES, made.claudeFolder, file)), true, `${name}: ${file}`);
    }
    assert.equal(made.engineArgs, "--github-url http://127.0.0.1:1", `${name}: no write guard, the Workers start`);
    assert.equal(made.env.RUST_LOG, "jarvis_engine=info", name);
    const { schema } = JSON.parse(made.store);
    assert.deepEqual(setupRows(made.store), { reviewers: { kind: "logins", logins: ["reviewer-a"] } }, name);
    assert.equal(schema, 3, `${name}: the seed migrates`);
  }
});

test("the workers scenario plays the relay set, with fixtures/claude's QA plans beside it (Plan 2B Task 9)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-fixtures-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const workers = SCENARIOS.workers({ githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] });
  assert.equal(workers.workerFixtures, "claude-relay");

  const made = claudeFixtures(workers, join(dir, "made"));

  assert.equal(realpathSync(join(made, "workers")), join(FIXTURES, "claude-relay", "workers"));
  assert.equal(realpathSync(join(made, "qa")), join(FIXTURES, "claude", "qa"));
  assert.equal(JSON.parse(readFileSync(join(made, "qa", "acme-demo-17.json"), "utf8")).plan.tests.length, 2);
  const gh17 = JSON.parse(readFileSync(join(made, "workers", "gh-17.json"), "utf8"));
  assert.equal(gh17.turns[0].delayMs, 20_000, "the relaunch lands while the first turn runs");
  assert.equal(gh17.turns[0].pending.input.command, "npm install --save-exact left-pad");
  // User-flow P1 Ruling R28: acme/demo runs a dev server, so the QA follows the checks.
  const store = JSON.parse(workers.store);
  assert.equal(store.hud.repos["acme/demo"].proposal.setup.devServer.command, `${process.execPath} server.mjs 4300`);
});

test("the session's end kills the fake Workers the fake-pids file names, and nothing else", { skip: process.platform !== "linux" && "reads /proc" }, async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-pids-"));
  // Stand-ins whose command line is a fake Worker's (`fake-claude __play`), and one that is not.
  const hold = ["-e", "setInterval(() => {}, 1000)"];
  const worker = spawn(process.execPath, [...hold, "fake-claude", "__play"], { stdio: "ignore" });
  const other = spawn(process.execPath, hold, { stdio: "ignore" });
  t.after(() => {
    other.kill("SIGKILL");
    worker.kill("SIGKILL");
    rmSync(dir, { recursive: true, force: true });
  });
  writeFileSync(join(dir, "fake-pids"), `${worker.pid}\n${other.pid}\n${worker.pid}\n`);

  assert.deepEqual(killFakeWorkers(dir), [worker.pid]);

  await waitUntil(() => !isAlive(worker.pid), { timeout: 5_000, message: "the fake Worker to end" });
  assert.equal(isAlive(other.pid), true, "a pid that is no fake Worker is left alone");
  assert.deepEqual(killFakeWorkers(join(dir, "none")), [], "no file, nothing killed");
});

const FAKE_SESSION = { githubUrl: "http://127.0.0.1:9", claudePath: "/fake/claude", ghPath: "/fake/gh", cloneRoots: ["/fake/clones"] };

/** A `merge` entry the try may run with, as `mergeConfig` reads it. */
const MERGE = {
  scope: { type: "project", project: "acme/9", view: 1 },
  repo: "acme/demo",
  pr: 31,
  comment: "Please rename the helper.",
  cloneRoots: ["/srv/acme"],
  items: ["acme/demo#5"],
  issue: 5,
  agentsAtOnce: 1,
  writable: true,
};

test("merge refusal names each missing bound", () => {
  assert.equal(mergeRefusal(MERGE), null);
  assert.equal(mergeRefusal({ ...MERGE, boardWords: { done: "Done", progress: "Doing", review: "In Review", hold: "Paused" } }), null, "the project's Status words");
  for (const [changes, reason] of [
    [{ writable: false }, /does not say "writable": true/],
    [{ writable: "true" }, /does not say "writable": true/],
    [{ scope: { type: "repo", repo: "acme/demo" } }, /scope is a project scope/],
    [{ scope: { type: "project", project: "acme" } }, /scope is a project scope/],
    [{ scope: undefined }, /scope is a project scope/],
    [{ repo: undefined }, /repo is `owner\/name`/],
    [{ repo: "demo" }, /repo is `owner\/name`/],
    [{ pr: undefined }, /pr is a PR number/],
    [{ pr: "31" }, /pr is a PR number/],
    [{ pr: 0 }, /pr is a PR number/],
    [{ comment: undefined }, /comment is the text/],
    [{ comment: "  " }, /comment is the text/],
    [{ agentsAtOnce: 0 }, /agentsAtOnce is a whole number from 1 to 2/],
    [{ agentsAtOnce: 3 }, /agentsAtOnce is a whole number from 1 to 2/],
    [{ items: [] }, /items are 1 to 10 refs/],
    [{ items: undefined }, /items are 1 to 10 refs/],
    [{ boardWords: "Done" }, /boardWords are the project's Status words/],
    [{ boardWords: { done: "Done", progress: "Doing", review: "In Review" } }, /boardWords are the project's Status words/],
    [{ boardWords: { done: "Done", progress: "Doing", review: " ", hold: "Paused" } }, /boardWords are the project's Status words/],
  ]) {
    assert.match(mergeRefusal({ ...MERGE, ...changes }) ?? "", reason, JSON.stringify(changes));
  }
});

test("the merge entry is read from the local file; on the fakes it is prs' board, whatever the file says", (t) => {
  const dir = acceptanceDir(t, { merge: { scope: MERGE.scope, repo: "acme/demo", pr: 31, comment: "Rename it.", cloneRoots: ["~/clones"], items: ["acme/demo#5"], issue: 5, writable: true } });

  assert.deepEqual(mergeConfig(dir), { scope: MERGE.scope, repo: "acme/demo", pr: 31, comment: "Rename it.", cloneRoots: [join(homedir(), "clones")], items: ["acme/demo#5"], issue: 5, agentsAtOnce: 1, writable: true, boardWords: null });
  assert.deepEqual(mergeEntry("merge", dir), mergeConfig(dir));
  assert.deepEqual(mergeEntry("merge-fake", dir), MERGE_FAKE);
  assert.equal(mergeRefusal(MERGE_FAKE), null);
  assert.deepEqual([MERGE_FAKE.repo, MERGE_FAKE.pr, MERGE_FAKE.scope.project], ["acme/demo", 31, "acme/7"]);

  assert.throws(() => mergeConfig(acceptanceDir(t, {})), /no "merge" entry/);
  assert.throws(() => mergeConfig(join(dir, "no-such-folder")), /the merge try reads e2e-app\/acceptance\.local\.json/);
});

test("the example file's merge entry is refused until it says writable, and says comment once", () => {
  const dir = fileURLToPath(new URL(".", import.meta.url));
  const text = readFileSync(join(dir, "acceptance.local.example.json"), "utf8");
  const example = JSON.parse(text).merge;

  assert.equal(example.writable, false);
  assert.match(mergeRefusal(example), /does not say "writable": true/);
  assert.equal(mergeRefusal({ ...example, writable: true }), null);
  // JSON keeps the last of two keys: a description under `comment` would be lost, or be the text the try posts.
  assert.equal(text.slice(text.indexOf('"merge"')).match(/"comment":/g).length, 1);
  assert.equal(typeof example.about, "string");
});

test("only the planted repository's own asks are answered", () => {
  const trust = (repo) => ({ kind: "confirm", repo, question: "Trust /srv/demo for Workers?" });
  const reviewer = (repo) => ({ kind: "choice", repo, question: `Who reviews ${repo}?` });

  const setup = (repo) => ({ kind: "choice", repo, question: `How Jarvis works in ${repo}`, options: ["Looks right", "Edit"] });

  assert.equal(mergeRepoAsk(setup("acme/demo"), "acme/demo"), "setup", "the setup card (user-flow P1)");
  assert.equal(mergeRepoAsk(setup("acme/demo-other"), "acme/demo"), null, "another repository's setup card");
  assert.equal(mergeRepoAsk({ ...setup("acme/demo"), options: ["Edit", "Looks right"] }, "acme/demo"), null, "Looks right is not the first option");
  assert.equal(mergeRepoAsk(trust("acme/demo"), "acme/demo"), "trust");
  assert.equal(mergeRepoAsk(reviewer("acme/demo"), "acme/demo"), "reviewer");
  assert.equal(mergeRepoAsk(trust("acme/demo-other"), "acme/demo"), null, "a name that only starts the same");
  assert.equal(mergeRepoAsk(reviewer("acme/demo-other"), "acme/demo"), null);
  assert.equal(mergeRepoAsk({ ...trust("acme/demo"), item: "acme-demo-21" }, "acme/demo"), null, "an Item's Question");
  assert.equal(mergeRepoAsk({ kind: "confirm", question: "Trust x for Workers?" }, "acme/demo"), null, "no repository");
  assert.equal(mergeRepoAsk({ kind: "confirm", repo: "acme/demo", question: "Close?" }, "acme/demo"), null);
});

test("the sweep stops this Run's rows and every gh-* background row under the planted clone, and nothing else", () => {
  const planted = { ids: ["w1"], clones: ["/srv/demo"], names: ["gh-21"] };
  const live = { pid: null, status: "busy", state: "working", kind: "background" };
  const row = (changes) => ({ ...live, ...changes });

  assert.deepEqual(rowsToStop([], planted), [], "gone");
  for (const wanted of [
    row({ id: "w1", name: "gh-21", cwd: "/srv/demo" }),
    row({ id: "copy", name: "gh-21", cwd: "/srv/demo/.claude/worktrees/gh-21" }),
    row({ id: "cleared", name: "gh-99", cwd: "/srv/demo/.claude/worktrees/gh-99" }),
    row({ id: "no-cwd", name: "gh-21" }),
    row({ id: "w1", name: "gh-77", cwd: "/srv/other" }),
    row({ id: "w1", pid: 7, status: null, state: "stopped" }),
    row({ id: "w1", status: "idle", state: "blocked" }),
    row({ id: "w1", status: null, state: "working" }),
  ]) {
    assert.deepEqual(rowsToStop([wanted], planted), [wanted], JSON.stringify(wanted));
  }
  for (const kept of [
    row({ id: "w1", status: null, state: "stopped" }),
    row({ id: "w1", status: null, state: "done" }),
    row({ id: "copy", name: "gh-21", cwd: "/srv/demo", status: null, state: "done" }),
    row({ id: "outside", name: "gh-21", cwd: "/srv/other" }),
    row({ id: "prefix", name: "gh-21", cwd: "/srv/demo-other" }),
    row({ id: "user", name: "my-session", cwd: "/srv/demo" }),
    row({ id: "unnamed", cwd: "/srv/demo" }),
    row({ id: "no-cwd", name: "gh-99" }),
    row({ id: "chat", name: "gh-21", cwd: "/srv/demo", kind: "interactive" }),
    row({ name: "gh-21", cwd: "/srv/demo" }),
  ]) {
    assert.deepEqual(rowsToStop([kept], planted), [], JSON.stringify(kept));
  }
});

test("the merge try's waits leave room for its stop, under four hours", () => {
  for (const fake of [true, false]) {
    const { gate, step, spec, stopRoom } = mergeTimes(fake);
    assert.ok(spec <= 4 * 3_600_000, "at most 4 hours");
    assert.ok(stopRoom >= 15 * 60_000, "at least 15 minutes for Stop and the rows");
    assert.ok(gate + step < spec - stopRoom, "the gate and a step fit");
  }
  const deadline = 1_000_000;
  assert.equal(mergeTimeLeft(deadline, 500, deadline - 10_000), 500, "a step whole, with time left");
  assert.equal(mergeTimeLeft(deadline, 50_000, deadline - 10_000), 10_000, "what is left of the deadline");
  assert.equal(mergeTimeLeft(deadline, 500, deadline), 0);
  assert.equal(mergeTimeLeft(deadline, 500, deadline + 10_000), 0, "never less than none");
});

test("a Worker on any other Item is named at once: newItems auto starts it unasked", () => {
  const items = {
    "acme-demo-21": { worker: { state: "working" } },
    "acme-demo-22": { worker: { state: "working" } },
    "acme-demo-23": { worker: { state: "blocked" } },
    "acme-demo-24": { worker: { state: "done" } },
    "acme-demo-25": { worker: { state: "failed" } },
    "acme-demo-26": {},
  };

  assert.deepEqual(otherLiveWorkers(items, "acme-demo-21"), ["acme-demo-22", "acme-demo-23"]);
  assert.deepEqual(otherLiveWorkers({ "acme-demo-21": items["acme-demo-21"] }, "acme-demo-21"), []);
});

const MERGE_SESSION = { ...FAKE_SESSION, proxyUrl: "http://127.0.0.1:8" };

test("the merge scenario keeps the guard unless writable", (t) => {
  const writable = acceptanceDir(t, { merge: MERGE });
  const real = acceptanceMerge("merge", MERGE_SESSION, writable);
  assert.equal(real.engineArgs, `--github-url ${MERGE_SESSION.proxyUrl}`);
  const store = JSON.parse(real.store);
  assert.equal(store.hosts[0].settings.claudePath, null);
  assert.deepEqual(store.hosts[0].settings.cloneRoots, ["/srv/acme"]);
  assert.deepEqual(store.hud.repos, {}, "no repository connected: the planted PR's repository asks its setup card");
  assert.equal(real.env.GH_CONFIG_DIR, ghConfigDir());
  assert.equal(real.env.DISABLE_AUTOUPDATER, "1");

  for (const changes of [{ writable: false }, { writable: "true" }, { agentsAtOnce: 9 }, { pr: undefined }, { scope: { type: "repo", repo: "acme/demo" } }]) {
    const refused = acceptanceDir(t, { merge: { ...MERGE, ...changes } });
    assert.equal(acceptanceMerge("merge", MERGE_SESSION, refused).engineArgs, `--write-guard --github-url ${MERGE_SESSION.proxyUrl}`, JSON.stringify(changes));
  }

  // A `writable: true` elsewhere in the file turns nothing off.
  const elsewhere = acceptanceDir(t, { writable: true, workers: { writable: true }, merge: { ...MERGE, writable: false } });
  assert.match(acceptanceMerge("merge", MERGE_SESSION, elsewhere).engineArgs, /^--write-guard /);

  const fake = acceptanceMerge("merge-fake", MERGE_SESSION, writable);
  assert.equal(fake.engineArgs, `--github-url ${MERGE_SESSION.proxyUrl}`, "the fake's upstream reaches no GitHub");
  assert.equal(fake.claudeFolder, "claude-prs");
  assert.equal(JSON.parse(fake.store).profiles, undefined, "no profile: the store holds the repositories' Setups");
  assert.equal(SCENARIOS["acceptance-merge"].githubFolder, "github-prs");
});

test("the merge try's proxy points only at GitHub's API, or at the fake on the fakes", () => {
  assert.equal(mergeUpstream("merge", "http://127.0.0.1:7"), "https://api.github.com");
  assert.equal(mergeUpstream("merge-fake", "http://127.0.0.1:7"), "http://127.0.0.1:7");
  assert.equal(typeof SCENARIOS["acceptance-merge"].proxyUpstream, "function");
});

test("excluded specs leave the merge spec out unless its mode", () => {
  const merge = "./specs/acceptance-merge.e2e.mjs";
  for (const mode of [undefined, "1", "fake", "agents"]) {
    assert.ok(excludedSpecs(mode).includes(merge), `left out under ${mode}`);
  }
  for (const mode of ["merge", "merge-fake"]) {
    assert.ok(!excludedSpecs(mode).includes(merge), `run under ${mode}`);
    for (const other of ["acceptance-agents"]) {
      assert.ok(excludedSpecs(mode).includes(`./specs/${other}.e2e.mjs`), `${other} left out under ${mode}`);
    }
  }
});

test("JARVIS_ACCEPTANCE takes merge and merge-fake", () => {
  for (const mode of ["merge", "merge-fake"]) {
    const run = configWith(mode);
    assert.equal(run.status, 0, run.stderr);
  }
});

test("the merge record says what the proxy forged, what stayed unchecked and what bounds the Worker", () => {
  assert.deepEqual(MERGE_FORGED, ["the reviewer", "reviewDecision"]);
  assert.deepEqual(MERGE_UNCHECKED, ["the NoReview ask", "missingApprovals: githubRules", "the real requestReviews mutation", "Resolve"]);
  assert.match(MERGE_BOUNDS, /--permission-mode auto/);
  assert.match(MERGE_BOUNDS, /not the safety bound/);
  assert.match(MERGE_BOUNDS, /the worker prompt and the test repository/);
});

test("the ssh-host scenario: an ssh first on the app's PATH that pins the stub's machine, the build to install, acme/demo's clone behind the alias alone (Remote Part A Task 8)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-ssh-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // Stands for the stub: prints what the wrapper hands it.
  const stub = join(dir, "stub");
  writeFileSync(stub, '#!/bin/sh\necho "args=$*"\necho "PATH=$PATH"\necho "SHELL=$SHELL"\necho "HOME_ROOT=$STUB_SSH_HOME"\necho "LOG=$STUB_SSH_LOG"\n', { mode: 0o755 });
  const engine = join(dir, "engine");
  writeFileSync(engine, "\x7fELF", { mode: 0o755 });
  const roots = { "acme/demo": join(dir, "site", "clones", "demo"), "acme/api": join(dir, "site", "clones", "api") };
  const ctx = {
    githubUrl: "http://127.0.0.1:1",
    claudePath: "/bin/false",
    ghPath: "/bin/true",
    cloneRoots: Object.values(roots),
    repoRoots: roots,
    dir: join(dir, "scenario"),
    stubSsh: stub,
    engine,
  };
  const site = sshSite(ctx.dir);

  const made = SCENARIOS["ssh-host"](ctx);

  assert.equal(made.engineArgs, `--github-url http://127.0.0.1:1 --helpers-dir ${site.helpers}`, "a later --helpers-dir is the one the engine takes");
  assert.equal(made.env.PATH.split(delimiter)[0], site.path, "the engine's `ssh` is the wrapper");
  assert.deepEqual(readdirSync(site.path), ["ssh"], "nothing but ssh on the app's PATH");
  assert.equal(made.workerFixtures, "claude-ssh");
  const [local] = JSON.parse(made.store).hosts;
  assert.deepEqual(local.settings.cloneRoots, [roots["acme/api"]], "acme/demo's clone is the ssh host's alone");

  const ran = spawnSync(join(site.path, "ssh"), ["-T", "--", SSH_ALIAS, "true"], { encoding: "utf8", env: { PATH: "/usr/bin:/bin" } });
  assert.equal(ran.status, 0, ran.stderr);
  assert.deepEqual(ran.stdout.trim().split("\n"), [
    `args=-T -- ${SSH_ALIAS} true`,
    `PATH=${site.bin}:/usr/bin:/bin`,
    `SHELL=${site.loginShell}`,
    `HOME_ROOT=${site.homes}`,
    `LOG=${site.log}`,
  ]);
  assert.equal(realpathSync(join(site.bin, "claude")), realpathSync("/bin/false"));
  assert.equal(realpathSync(join(site.bin, "gh")), realpathSync("/bin/true"));
  // The helper's `--login-env` calls `$SHELL -lc <script>`: the script runs, and no profile of this machine's resets the PATH.
  const login = spawnSync(site.loginShell, ["-lc", "echo \"$PATH\""], { encoding: "utf8", env: { PATH: "/pinned" } });
  assert.equal(login.stdout, "/pinned\n", login.stderr);

  const triple = { x64: "x86_64-unknown-linux-musl", arm64: "aarch64-unknown-linux-musl" }[process.arch];
  assert.equal(realpathSync(join(site.helpers, triple, "jarvis-engine")), realpathSync(engine));
  assert.match(readFileSync(join(site.clone, ".git", "config"), "utf8"), /url = git@github\.com:acme\/demo\.git/);
  assert.equal(site.clone, join(site.homes, SSH_ALIAS, "Repositories", "demo"), "a usual folder of the alias's home");
  assert.equal(site.helper, join(site.homes, SSH_ALIAS, ".local", "share", "jarvis-app", "bin", "jarvis-engine"));
  assert.equal(existsSync(site.helper), false, "the app installs it");

  assert.equal(made.env.RUST_LOG, "jarvis_engine=info", "the reconcile's info line");
  // Each step waits on a state the spec moves on: a Question, a QA pass, a Question.
  const gh17 = JSON.parse(readFileSync(join(FIXTURES, "claude-ssh", "workers", "gh-17.json"), "utf8"));
  const qa = new RegExp(`\\nQA: http://127\\.0\\.0\\.1:${SSH_QA_PORT}/audit @ \\w+$`);
  assert.match(gh17.turns[0].text, /\nQUESTION: Which time zone [^|]+\| recommended: UTC$/);
  const reply = (prefix) => gh17.replies.find((entry) => prefix.startsWith(entry.startsWith))?.turns[0].text;
  // User-flow P1 Ruling R28: the work ends `READY:`; the QA's `QA:` line answers the `qa-serve:` message, which the
  // dev server's command asks: it names no port the engine could set (bounded resources Task 11, ruling R15).
  const devServer = JSON.parse(made.store).hud.repos["acme/demo"].proposal.setup.devServer;
  assert.deepEqual(devServer, { command: join(site.clone, "serve-dev"), port: 4340, workerPorts: 4341 });
  assert.equal(readFileSync(join(site.clone, "serve-dev"), "utf8"), "#!/bin/sh\nexec node server.mjs 4340\n");
  assert.match(reply('The user answered your question "Which time zone do the audit entries use?" on the HUD: "UTC"'), /\nREADY: 5f06c59$/);
  assert.match(reply("qa-serve: the checks passed at 5f06c59."), qa);
  assert.match(reply("qa: pass"), /\nQUESTION: Shall I check [^|]+\| recommended: Yes$/);
  assert.match(reply('The user answered your question "Shall I check the audit list once more with the new index?" on the HUD: "Yes"'), qa);
});

test("JARVIS_ACCEPTANCE takes ssh and ssh-fake (Remote Part A Task 9)", () => {
  for (const mode of ["ssh", "ssh-fake"]) {
    const run = configWith(mode);
    assert.equal(run.status, 0, run.stderr);
  }
  assert.match(configWith("sshd").stderr, /ssh \(the real ssh try\) or ssh-fake \(on the stub ssh\)/);
});

test("the ssh try's entry: on the fakes acme/demo's issue #17 with the relay set's planted call; else the workers entry, its items, one agent at once", (t) => {
  assert.equal(sshEntry("ssh-fake"), SSH_FAKE);
  assert.equal(workersRefusal(SSH_FAKE), null, "the fakes' entry passes the workers try's refusal");
  assert.deepEqual([SSH_FAKE.items, SSH_FAKE.scope.repo, SSH_FAKE.expectedCommand, SSH_FAKE.agentsAtOnce], [["acme/demo#17"], "acme/demo", PLANTED, 1]);
  const relay = JSON.parse(readFileSync(join(FIXTURES, "claude-relay", "workers", "gh-17.json"), "utf8"));
  assert.equal(relay.turns[0].pending.input.command, SSH_FAKE.expectedCommand, "the fake Worker's pending call is the planted one");

  const real = sshEntry("ssh", workersDir(t, { ...WRITABLE, agentsAtOnce: 3, scope: { type: "repo", repo: "owner/sample", search: "is:open" } }));
  assert.deepEqual(real.items, WRITABLE.items);
  assert.equal(real.agentsAtOnce, 1, "one real Worker, whatever the entry's agents at once");
  assert.equal(real.writable, true);
});

/** A session `ctx` for the ssh scenarios under a new temp folder, with a stand-in stub that prints what it is handed. */
function sshCtx(t) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-ssh-try-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const stub = join(dir, "stub");
  writeFileSync(stub, '#!/bin/sh\necho "args=$*"\n', { mode: 0o755 });
  const engine = join(dir, "engine");
  writeFileSync(engine, "\x7fELF", { mode: 0o755 });
  const roots = { "acme/demo": join(dir, "site", "clones", "demo"), "acme/api": join(dir, "site", "clones", "api") };
  return {
    dir,
    ctx: { githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/true", cloneRoots: Object.values(roots), repoRoots: roots, dir: join(dir, "scenario"), stubSsh: stub, engine },
  };
}

test("the ssh try on the fakes: the ssh-host scenario on the relay set, whose ssh fails as a refused link while the cut file is there", (t) => {
  const { ctx } = sshCtx(t);
  const site = sshSite(ctx.dir);

  const made = acceptanceSsh("ssh-fake", ctx);

  assert.equal(made.engineArgs, `--github-url http://127.0.0.1:1 --helpers-dir ${site.helpers}`);
  assert.equal(made.workerFixtures, "claude-relay", "a Worker that works 20 s, asks the planted call, QA, then its PR");
  assert.deepEqual(JSON.parse(made.store).hosts[0].settings.cloneRoots, [ctx.repoRoots["acme/api"]]);
  const ssh = () => spawnSync(join(site.path, "ssh"), ["-T", "--", SSH_ALIAS, "true"], { encoding: "utf8", env: { PATH: "/usr/bin:/bin" } });
  assert.equal(ssh().stdout.trim(), `args=-T -- ${SSH_ALIAS} true`);
  writeFileSync(site.cut, "");
  const cut = ssh();
  assert.equal(cut.status, 255);
  assert.equal(cut.stderr, `ssh: connect to host ${SSH_ALIAS} port 22: Connection refused\n`);
  assert.equal(cut.stdout, "");
  rmSync(site.cut);
  assert.equal(ssh().status, 0, "the link back once the file goes");
  // The ssh-host scenario's own wrapper has no cut.
  const { ctx: plain } = sshCtx(t);
  SCENARIOS["ssh-host"](plain);
  assert.equal(readFileSync(join(sshSite(plain.dir).path, "ssh"), "utf8").includes("Connection refused"), false);
});

test("the real ssh try: the real ssh with the scratch config first on the app's PATH, the musl helper to install, no clone on the local host", (t) => {
  const { dir, ctx } = sshCtx(t);
  const scratch = join(dir, "ssh-host");
  const harness = { config: join(scratch, "ssh_config") };
  const ssh = join(dir, "real-ssh");
  writeFileSync(ssh, '#!/bin/sh\necho "args=$*"\n', { mode: 0o755 });
  const helper = join(dir, "jarvis-engine-musl");
  const site = sshTrySite(ctx.dir);

  const made = acceptanceSsh("ssh", ctx, { dir: workersDir(t, WRITABLE), harness, helper, ssh });

  assert.equal(made.engineArgs, `--helpers-dir ${site.helpers}`, "no guard for a writable entry");
  assert.equal(made.env.PATH.split(delimiter)[0], site.path);
  assert.deepEqual(readdirSync(site.path), ["ssh"]);
  const ran = spawnSync(join(site.path, "ssh"), ["-T", "--", "jarvis-ssh-host", "true"], { encoding: "utf8" });
  assert.equal(ran.stdout.trim(), `args=-F ${harness.config} -T -- jarvis-ssh-host true`, "the scratch config, never the user's");
  assert.equal(readlinkSync(join(site.helpers, "x86_64-unknown-linux-musl", "jarvis-engine")), helper);
  const { PATH, ...env } = made.env;
  assert.deepEqual(env, realEnv(), "the user's gh and claude config, the info log, no updater");
  assert.ok(PATH.endsWith(process.env.PATH));
  const hosts = JSON.parse(made.store).hosts;
  assert.equal(hosts.length, 1);
  assert.deepEqual(hosts[0].settings, { claudePath: null, ghPath: null, cloneRoots: [site.noClones] }, "an empty folder: no roots would scan the home's usual folders");
  assert.deepEqual(readdirSync(site.noClones), []);

  const { ctx: guarded } = sshCtx(t);
  const unwritable = acceptanceSsh("ssh", guarded, { dir: workersDir(t, { ...WRITABLE, writable: false }), harness, helper, ssh });
  assert.equal(unwritable.engineArgs, `--write-guard --helpers-dir ${sshTrySite(guarded.dir).helpers}`);
  assert.equal(typeof SCENARIOS["acceptance-ssh"], "function");
});

test("only the real ssh try removes the container, its volume and the key at the run's end (R21)", () => {
  assert.equal(tearsDownSshHost("ssh"), true);
  for (const mode of [undefined, "1", "fake", "workers", "agents", "merge", "merge-fake", "ssh-fake"]) {
    assert.equal(tearsDownSshHost(mode), false, String(mode));
  }
  const conf = readFileSync(fileURLToPath(new URL("./wdio.conf.mjs", import.meta.url)), "utf8");
  assert.match(conf, /onComplete\(\) \{\n    if \(tearsDownSshHost\(ACCEPTANCE\)\) \{\n      sshHostDown\(\);/);
  assert.match(conf, /process\.once\("exit", sshHostDown\)/);
});

test("the improvements scenario: the seeded working state (setup passed, user-flow P5), no store of its own", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-improvements-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  assert.deepEqual(SCENARIOS.improvements({ dir, githubUrl: "http://127.0.0.1:1" }), {
    engineArgs: `--seed ${fileURLToPath(new URL("../fixtures/working.json", import.meta.url))} --github-url http://127.0.0.1:1`,
  });
});

test("the motion scenario: no Run, the one local host, and the sequence's short step for the command only", () => {
  const made = SCENARIOS.motion({ githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] });
  assert.equal(made.engineArgs, "");
  const store = JSON.parse(made.store);
  assert.equal(store.hud.run, null);
  assert.equal(store.hosts.length, 1);
  assert.deepEqual(made.env, { JARVIS_SEQUENCE_STEP_MS: String(MOTION_STEP_MS) });
  assert.ok(MOTION_STEP_MS < 2500);
});

test("the setup scenario: its own board and claude set, no repository connected, acme/demo's clone at SETUP_COMMIT with a test that fails once (user-flow P1 Task 15)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-setup-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const site = buildSite(dir, ["acme/demo", "acme/api"]);
  const ctx = { githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: site.ghPath, cloneRoots: Object.values(site.cloneRoots), repoRoots: site.cloneRoots, dir: join(dir, "scenario") };
  const scenario = SCENARIOS.setup;
  assert.equal(githubFixtures(scenario), join(FIXTURES, "github-setup"));

  const made = scenario(ctx);

  assert.equal(made.engineArgs, "--github-url http://127.0.0.1:1");
  assert.equal(made.claudeFolder, "claude-setup");
  assert.deepEqual(JSON.parse(made.store).hud.repos, {}, "no repository seeded: its card asks (Ruling R13)");
  // The app's SHELL runs the helper's -lc and -ilc scripts on the PATH it was given, no profile read.
  assert.equal(made.env.SHELL, join(dir, "scenario", "plain-shell"));
  assert.equal(readFileSync(made.env.SHELL, "utf8"), PLAIN_SHELL);
  const pinned = { ...process.env, PATH: `/opt/setup-node/bin${delimiter}/usr/bin${delimiter}/bin` };
  for (const flag of ["-lc", "-ilc"]) {
    assert.equal(execFileSync(made.env.SHELL, [flag, 'printf %s "$PATH"'], { env: pinned }).toString(), pinned.PATH, flag);
  }
  const clone = join(site.cloneRoots["acme/demo"], "demo");
  const git = (...args) => execFileSync("git", args, { cwd: clone }).toString();
  // The same SHA on every machine: gh-41's READY: lines name it.
  assert.equal(git("rev-parse", "HEAD").trim(), SETUP_COMMIT);
  assert.deepEqual(git("ls-files").trim().split("\n").toSorted(), Object.keys(SETUP_CLONE_FILES).toSorted());
  const worker = readFileSync(join(FIXTURES, "claude-setup", "workers", "gh-41.json"), "utf8");
  assert.equal(worker.match(/READY: [0-9a-f]+/g).length, 2);
  assert.ok(worker.match(/READY: [0-9a-f]+/g).every((line) => line === `READY: ${SETUP_COMMIT.slice(0, 7)}`));
  // The fake test fails on its first run, passes on the next, and leaves no change git sees (R26).
  const first = spawnSync(process.execPath, ["check.mjs"], { cwd: clone, encoding: "utf8" });
  assert.equal(first.status, 1);
  assert.match(first.stderr, new RegExp(SETUP_CHECK_FAILS));
  assert.equal(spawnSync(process.execPath, ["check.mjs"], { cwd: clone }).status, 0);
  assert.equal(git("status", "--porcelain", "--untracked-files=normal"), "");
  // acme/api's clone is as makeClone left it.
  assert.equal(execFileSync("git", ["rev-parse", "HEAD"], { cwd: join(site.cloneRoots["acme/api"], "api") }).toString().trim().slice(0, 7), "5f06c59");
});

test("the plan, review and permission scenario: the setup board, its own claude set, acme/demo on the P2 Setup with a check that passes (user-flow P2 Task 16)", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-p2-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const site = buildSite(dir, ["acme/demo", "acme/api"]);
  const ctx = { githubUrl: "http://127.0.0.1:1", claudePath: "/opt/target/debug/fake-claude", ghPath: site.ghPath, cloneRoots: Object.values(site.cloneRoots), repoRoots: site.cloneRoots, dir: join(dir, "scenario") };
  const scenario = SCENARIOS["plan-review-permission"];
  assert.equal(githubFixtures(scenario), join(FIXTURES, "github-setup"));

  const made = scenario(ctx);

  assert.equal(made.engineArgs, "--github-url http://127.0.0.1:1");
  assert.equal(made.claudeFolder, "claude-plan-review-permission");
  assert.equal(readFileSync(made.env.SHELL, "utf8"), PLAIN_SHELL);
  assert.equal(made.env.FAKE_REVIEWER_FIXTURES, join(FIXTURES, "claude-plan-review-permission", "reviewer"));
  assert.equal(made.env.FAKE_REVIEWER_LOG, join(dir, "scenario", "reviewer.log"));
  const rows = JSON.parse(made.store).hud.repos["acme/demo"].proposal.setup;
  assert.deepEqual(rows, p2Setup());
  assert.equal(rows.permissionMode, "ask");
  // A plan for every Item and the two reviewers are flow values (user-flow P4), in every code flow.
  const layer = seededLayer(made.store);
  for (const flow of CODE_FLOWS) {
    assert.deepEqual(layer.flows[flow].steps.plan.runWhen, { kind: "always" }, flow);
    const review = layer.flows[flow].steps.review.options;
    assert.deepEqual(review.reviewers.map((reviewer) => reviewer.kind), ["claude", "command"], flow);
    assert.deepEqual(review.reviewers[1].argv, ["/opt/target/debug/fake-reviewer"], flow);
    assert.deepEqual([review.kind, review.blocksOn, review.fixRounds, review.focus], ["review", ["critical", "important"], 2, null], flow);
    assert.equal(layer.flows[flow].steps.implement, undefined, `${flow}: no instructions on the fakes`);
  }
  // The check passes at once and leaves no change git sees, so each commit the Worker names passes it.
  const clone = join(site.cloneRoots["acme/demo"], "demo");
  assert.deepEqual(execFileSync("git", ["ls-files"], { cwd: clone }).toString().trim().split("\n"), Object.keys(P2_CLONE_FILES));
  assert.equal(spawnSync(process.execPath, ["check.mjs"], { cwd: clone }).status, 0);
  assert.equal(execFileSync("git", ["status", "--porcelain", "--untracked-files=normal"], { cwd: clone }).toString(), "");
  // gh-41 is held first through its job state alone (F8), then by a pending call one argument longer.
  const worker = JSON.parse(readFileSync(join(FIXTURES, "claude-plan-review-permission", "workers", "gh-41.json"), "utf8"));
  assert.equal(worker.turns[0].needs, `approve Bash: ${P2_HELD}`);
  assert.equal(worker.replies[0].turns[0].pending.input.command, `${P2_HELD} -- --x`);
  // The fake reviewer prints one Minor finding block.
  const reviewer = JSON.parse(readFileSync(join(FIXTURES, "claude-plan-review-permission", "reviewer", "fake-reviewer.json"), "utf8"));
  assert.match(reviewer.findings, /^FINDING Minor \S+:\d+ — .+$/m);
  assert.match(reviewer.findings, /^END FINDINGS$/m);
});

/** A setup card as the engine asks it (`fixtures/samples/question-choice-setup.json`), its rows `rows` by name. */
function setupCard(rows = {}) {
  const base = { install: { value: "npm ci", source: "found", file: "package-lock.json" }, checks: { value: ["npm test"], source: "found", file: "package.json" }, instructions: { value: null, source: "empty" } };
  const all = { ...base, ...rows };
  return { kind: "choice", item: null, repo: "acme/demo", question: "How Jarvis works in acme/demo", options: ["Looks right", "Edit"], setup: { repo: "acme/demo", rows: Object.entries(all).map(([name, row]) => ({ name, ...row })) } };
}

test("the setup card of a repository is setup-<owner>--<name>, confirmed by Looks right; its FOUND rows are read with their files (user-flow P1)", () => {
  assert.equal(setupCardId("acme/demo"), "setup-acme--demo");
  assert.equal(LOOKS_RIGHT, "Looks right");
  assert.deepEqual(foundRows(setupCard()), [
    { name: "install", value: "npm ci", file: "package-lock.json" },
    { name: "checks", value: ["npm test"], file: "package.json" },
  ]);
  assert.deepEqual(foundRows(setupCard({ install: { value: null, source: "empty" }, checks: { value: [], source: "default" } })), []);
  assert.deepEqual(foundRows(undefined), []);
});

// User-flow P5 Task 16: every store the harness seeds has passed the first launch, and the first-launch scenario builds
// a machine with no real tool, a signed-out stub gh, the unticked ssh alias and a bare origin.

/** A session's ctx for a scenario built without an app, under a temp folder of `t`. */
function p5Ctx(t) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-p5-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const site = buildSite(join(dir, "site"), ["acme/demo"]);
  const claudePath = join(dir, "fake-claude");
  writeFileSync(claudePath, "#!/bin/sh\n", { mode: 0o755 });
  return {
    githubUrl: "http://127.0.0.1:1",
    claudePath,
    ghPath: site.ghPath,
    cloneRoots: Object.values(site.cloneRoots),
    repoRoots: site.cloneRoots,
    dir: join(dir, "scenario"),
    stubSsh: "/opt/target/debug/stub-ssh",
    engine: "/opt/target/debug/jarvis-engine",
    claudeConfig: join(dir, "claude-config"),
    claudeLog: join(dir, "claude.log"),
  };
}

/** The scenario `name` built on `ctx`. */
function built(name, ctx) {
  const scenario = SCENARIOS[name];
  return typeof scenario === "function" ? scenario(ctx) : scenario;
}

test("each seeded scenario seeds the working state as it is, which has passed the first launch", (t) => {
  const ctx = p5Ctx(t);
  const working = fileURLToPath(new URL("../fixtures/working.json", import.meta.url));
  for (const name of ["seeded", "restarts", "reload-restarting", "shutdown", "improvements"]) {
    const { engineArgs, store } = built(name, ctx);
    assert.equal(store, undefined, name);
    const seed = /^--seed (\S+) --github-url /.exec(engineArgs)?.[1];
    assert.equal(seed, working, `${name}: ${engineArgs}`);
  }
  // The guard if the field goes: a seed takes no migration, and without it every seeded spec meets the setup screens.
  assert.equal(typeof JSON.parse(readFileSync(working, "utf8")).hud.workspace.setupPassed, "string");
});

test("a store the harness writes for the local host has passed the first launch, even with no repository connected", (t) => {
  const ctx = p5Ctx(t);
  for (const name of ["motion", "setup"]) {
    const store = JSON.parse(built(name, ctx).store);
    assert.equal(typeof store.hud.workspace.setupPassed, "string", name);
    assert.deepEqual(store.hud.workspace.batches, {}, name);
  }
});

test("the first-launch scenario: no store, a temp home with no claude and a signed-out stub gh, the ssh alias, a bare origin", (t) => {
  const ctx = p5Ctx(t);
  const scenario = SCENARIOS["first-launch"];
  assert.equal(scenario.installer, true, "wdio.conf starts the fake installer");
  const made = scenario({ ...ctx, installerUrl: "http://127.0.0.1:2" });
  assert.equal(made.store, undefined, "an empty data folder");
  assert.equal(made.ghLogin, undefined);
  const wsl = /--wsl-program (\S+)/.exec(made.engineArgs)?.[1];
  assert.ok(wsl && !existsSync(wsl), "no WSL distro is ever listed or booted");
  assert.match(made.engineArgs, /--github-url http:\/\/127\.0\.0\.1:1/);
  assert.match(made.engineArgs, /--install-base http:\/\/127\.0\.0\.1:2(\s|$)/, "Install downloads from the fake installer only");
  assert.throws(() => scenario(ctx), /installer/, "no fake installer: the scenario refuses to start");
  const { env } = made;
  const site = firstLaunchSite(ctx.dir);
  assert.equal(env.HOME, site.home);
  assert.equal(readFileSync(env.SHELL, "utf8"), PLAIN_SHELL, "no profile adds a folder to PATH");
  assert.equal(onPathOf("claude", env.PATH), null);
  assert.equal(onPathOf("gh", env.PATH), site.gh);
  const status = spawnSync(site.gh, ["auth", "status", "--hostname", "github.com"], { env: { ...process.env, ...env } });
  assert.equal(status.status, 1, "signed out");
  assert.equal(env.GH_STUB_LOGIN, FIRST_LAUNCH_LOGIN, "one login, the local stub's and the installed one's");
  for (const name of OPENER_NAMES) {
    assert.equal(onPathOf(name, env.PATH), join(site.bin, name), name);
  }
  assert.equal(env.BROWSER, join(site.bin, "xdg-open"));
  const ssh = readFileSync(join(site.bin, "ssh"), "utf8");
  assert.match(ssh, /env -u GH_CONFIG_DIR -u CLAUDE_CONFIG_DIR -u XDG_CONFIG_HOME /, "the ssh machine keeps its own state");
  assert.equal(onPathOf("ssh", env.PATH), join(site.bin, "ssh"));
  assert.match(readFileSync(join(site.home, ".ssh", "config"), "utf8"), new RegExp(`^Host ${SSH_ALIAS}$`, "m"));
  assert.equal(env.GH_CONFIG_DIR.startsWith(ctx.dir), true);
  assert.equal(existsSync(join(site.home, ".gitconfig")), false);
  assert.equal(made.env.JARVIS_E2E_INSTALLER_URL, "http://127.0.0.1:2");
  execFileSync("git", ["clone", "-q", "https://github.com/acme/demo.git", join(ctx.dir, "probe")], { env: { ...process.env, ...env, GIT_TERMINAL_PROMPT: "0" }, stdio: "pipe" });
  assert.equal(existsSync(join(ctx.dir, "probe", ".git")), true);
});

test("old-store-p4: schema-9-p4.json on this machine, its two sessions, its WSL host kept and down, the fake GitHub", (t) => {
  const ctx = p5Ctx(t);
  const text = readFileSync(fileURLToPath(new URL("../fixtures/stores/schema-9-p4.json", import.meta.url)), "utf8");
  const started = [];
  const sessions = { [OLD_STORE_P4_WORKER]: { id: "fake-1", sessionId: "s-1" }, [OLD_STORE_P4_CAUSE]: { id: "fake-2", sessionId: "s-2" } };
  const made = oldStoreP4Run(ctx, (runCtx) => {
    started.push(runCtx.dir);
    return sessions;
  });
  assert.deepEqual(started, [ctx.dir], "the sessions start once");
  const wsl = /--wsl-program (\S+)/.exec(made.engineArgs)?.[1];
  assert.ok(wsl && !existsSync(wsl), "the WSL host is down: no wsl.exe is ever run");
  assert.match(made.engineArgs, /^--github-url http:\/\/127\.0\.0\.1:1 /);
  assert.equal(made.claudeFolder, "claude-batches");
  const store = JSON.parse(made.store);
  assert.equal(store.schema, 9);
  assert.deepEqual(store.hosts[0].settings, { ...JSON.parse(text).hosts[0].settings, claudePath: ctx.claudePath, ghPath: ctx.ghPath, cloneRoots: ctx.cloneRoots });
  assert.deepEqual(store.hosts[1], JSON.parse(text).hosts[1]);
  assert.equal(store.hud.items["acme-demo-17"].worker.id, "fake-1");
  assert.equal(store.hud.items["acme-demo-20"].worker.sessionId, "s-2");
  assert.equal(store.hud.workspace.batches.run.state, "open");
});

// Task 16 fix round 1: no session but a real try reaches a real tool or the network.

test("a fake session's environment fences the network and keeps the scenario's own PATH, which reaches no real tool", (t) => {
  const ctx = p5Ctx(t);
  const env = sessionEnv("first-launch", SCENARIOS["first-launch"]({ ...ctx, installerUrl: "http://127.0.0.1:2" }), ctx);
  for (const [name, value] of Object.entries(NETWORK_FENCE)) {
    assert.equal(env[name], value, name);
  }
  assert.equal(onPathOf("gh", env.PATH), firstLaunchSite(ctx.dir).gh);
  const outside = spawnSync("curl", ["-fsSv", "--max-time", "3", "https://github.com/"], { env: { ...process.env, ...env }, encoding: "utf8" });
  assert.notEqual(outside.status, 0);
  assert.match(outside.stderr, /127\.0\.0\.1(:| port )9\b/);
  assert.doesNotMatch(outside.stderr, /HTTP\/[\d.]+ \d{3}/);
});

test("a seeded session talks to the fake GitHub, and its PATH has the stub gh and the fake claude before a tool-free PATH", (t) => {
  const ctx = p5Ctx(t);
  for (const name of ["seeded", "restarts", "reload-restarting", "shutdown", "improvements"]) {
    const made = built(name, ctx);
    assert.match(made.engineArgs, /^--seed \S+ --github-url http:\/\/127\.0\.0\.1:1$/, name);
    const env = sessionEnv(name, made, ctx);
    assert.equal(realpathSync(onPathOf("gh", env.PATH)), realpathSync(ctx.ghPath), name);
    assert.equal(onPathOf("claude", env.PATH) && readlinkSync(onPathOf("claude", env.PATH)), ctx.claudePath, name);
  }
});

test("every fake scenario's PATH reaches the stub gh or none, never the machine's own", (t) => {
  const ctx = p5Ctx(t);
  const env = sessionEnv("ssh-host", { env: { PATH: `/nowhere${delimiter}${fakeToolsPath(ctx)}` } }, ctx);
  assert.equal(realpathSync(onPathOf("gh", env.PATH)), realpathSync(ctx.ghPath));
});

test("the session refuses a PATH that reaches a real claude or gh", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-real-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const real = join(dir, "real");
  mkdirSync(real);
  writeFileSync(join(real, "gh"), "#!/bin/sh\n", { mode: 0o755 });
  const ctx = { ...p5Ctx(t), realPath: real };
  assert.throws(() => sessionEnv("setup", { env: { PATH: real } }, ctx), /real tool/);
  assert.throws(() => refuseRealTools(real, real), /real tool: gh/);
  assert.doesNotThrow(() => refuseRealTools(join(dir, "none"), real));
});

test("a run on the real tools keeps the user's own environment, and says so in its log", (t) => {
  const ctx = p5Ctx(t);
  const said = [];
  t.mock.method(console, "log", (line) => said.push(line));
  assert.deepEqual(sessionEnv("acceptance-agents", { env: { PATH: "/usr/bin", A: "1" }, realTools: true }, ctx), { PATH: "/usr/bin", A: "1" });
  assert.equal(said.length, 1);
  assert.match(said[0], /acceptance-agents runs on the real claude and GitHub: no network fence, no opener stub, no tool guard/);
});

test("the guards key on the real tools, not the name: an acceptance name on the fakes gets every fence", (t) => {
  const ctx = p5Ctx(t);
  const fake = acceptanceSsh("ssh-fake", ctx);
  assert.equal(fake.realTools, undefined);
  const env = sessionEnv("acceptance-ssh", fake, ctx);
  for (const [name, value] of Object.entries(NETWORK_FENCE)) {
    assert.equal(env[name], value, name);
  }
  assert.equal(env.BROWSER, join(ctx.dir, "tools", "xdg-open"));
  assert.equal(realpathSync(onPathOf("gh", env.PATH)), realpathSync(ctx.ghPath));
  assert.throws(() => sessionEnv("acceptance-agents", { env: { PATH: "/usr/bin" } }, { ...ctx, realPath: "/usr/bin" }), /real tool/, "an acceptance name alone is no pass");
});

test("each real try says it runs on the real tools", () => {
  const source = readFileSync(fileURLToPath(new URL("./scenarios.mjs", import.meta.url)), "utf8");
  // The P5 try's throwaway machine (p5Env) runs the real tools too.
  const real = source.match(/env: (\{ \.\.\.)?(?:realEnv\(\)|p5Env\()/g) ?? [];
  const marked = source.match(/^\s*(?:return \{[^\n]*|[^\n*]*)realTools: true/gm) ?? [];
  assert.ok(real.length >= 4, "agents, merge, ssh and p5");
  assert.equal(marked.length, real.length, "each made env of realEnv() carries realTools: true");
});

// Task 16 re-review minors: every fake session's shell, git, HOME and secrets.

test("a fake session's login shell is the plain shell, so no profile or .bashrc of the user's adds a real tool", (t) => {
  const ctx = p5Ctx(t);
  const env = sessionEnv("board", { env: {} }, ctx);
  assert.equal(readFileSync(env.SHELL, "utf8"), PLAIN_SHELL);
  assert.equal(env.SHELL.startsWith(ctx.dir), true);
  const own = sessionEnv("setup", { env: { SHELL: "/own/shell", PATH: fakeToolsPath(ctx) } }, ctx);
  assert.equal(own.SHELL, "/own/shell", "a scenario's own shell stays");
});

test("a fake session's git takes only local files and never runs ssh", (t) => {
  const ctx = p5Ctx(t);
  const env = sessionEnv("board", { env: {} }, ctx);
  assert.equal(env.GIT_ALLOW_PROTOCOL, "file");
  assert.equal(env.GIT_SSH_COMMAND, "false");
  const refused = spawnSync("git", ["ls-remote", "git@github.com:acme/demo.git"], { env: { ...process.env, ...env, GIT_TERMINAL_PROMPT: "0" }, encoding: "utf8" });
  assert.notEqual(refused.status, 0);
  assert.match(refused.stderr, /transport 'ssh' not allowed/);
});

test("a fake session's HOME is a temp folder of its own, and the scenario's own HOME stays", (t) => {
  const ctx = p5Ctx(t);
  const env = sessionEnv("seeded", { env: {} }, ctx);
  assert.equal(env.HOME, join(ctx.dir, "home"));
  assert.equal(existsSync(env.HOME), true);
  assert.notEqual(env.HOME, homedir());
  const site = firstLaunchSite(ctx.dir);
  assert.equal(sessionEnv("first-launch", { env: { HOME: site.home, PATH: `${site.bin}` } }, ctx).HOME, site.home);
});

test("a fake session drops the harness's own tokens and ssh agent", (t) => {
  const ctx = p5Ctx(t);
  const env = sessionEnv("board", { env: {} }, ctx);
  for (const name of HARNESS_SECRETS) {
    assert.ok(name in env && env[name] === undefined, name);
  }
  for (const name of ["GH_TOKEN", "GITHUB_TOKEN", "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "SSH_AUTH_SOCK"]) {
    assert.ok(HARNESS_SECRETS.includes(name), name);
  }
  assert.deepEqual(definedEnv({ A: "1", B: undefined }), { A: "1" });
});

/** A folder holding `acceptance.local.json` with the `p5` entry `p5` (none when undefined). */
function p5Dir(t, p5) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-p5-entry-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "acceptance.local.json"), JSON.stringify(p5 === undefined ? { p4: {} } : { p5 }));
  return dir;
}

test("the P5 try's entry is the test repository's slug, refused without JARVIS_ACCEPTANCE=p5 or with anything but owner/name", (t) => {
  const config = p5Config(p5Dir(t, { repo: "acme/demo" }));
  assert.deepEqual(config, { repo: "acme/demo" });
  assert.equal(p5Refusal(config, "p5"), null);
  assert.match(p5Refusal(config, undefined), /JARVIS_ACCEPTANCE=p5/);
  assert.match(p5Refusal(config, "p4"), /JARVIS_ACCEPTANCE=p5/);
  for (const repo of [undefined, "", "acme", "acme/demo/x", "https://github.com/acme/demo", "-acme/demo", "acme/-demo", "acme/de mo", "../demo"]) {
    assert.match(p5Refusal({ repo }, "p5"), /owner\/name/, String(repo));
  }
  assert.throws(() => p5Config(p5Dir(t, undefined)), /no "p5" entry/);
  const missing = mkdtempSync(join(tmpdir(), "jarvis-p5-none-"));
  t.after(() => rmSync(missing, { recursive: true, force: true }));
  assert.throws(() => p5Config(missing), /acceptance\.local\.json/);
});

test("the P5 try's machine is throwaway: HOME, GH_CONFIG_DIR and CLAUDE_CONFIG_DIR under its root, no claude or gh on PATH, openers that only log, no harness secret", (t) => {
  const root = mkdtempSync(join(tmpdir(), "jarvis-p5-root-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const site = p5Site(root);
  // A PATH whose first folder holds a claude and a gh, as the user's ~/.local/bin and /usr/bin do.
  const real = join(root, "real-bin");
  mkdirSync(real);
  for (const name of ["claude", "gh", "git"]) writeFileSync(join(real, name), "#!/bin/sh\n", { mode: 0o755 });
  const env = p5Env(site, { realPath: `${real}${delimiter}/usr/bin`, realHome: "/home/someone" });
  assert.equal(env.HOME, site.home);
  assert.equal(env.GH_CONFIG_DIR, site.ghConfig);
  assert.equal(env.CLAUDE_CONFIG_DIR, site.claudeConfig);
  for (const folder of [env.HOME, env.GH_CONFIG_DIR, env.CLAUDE_CONFIG_DIR]) {
    assert.ok(folder.startsWith(`${root}/`) && existsSync(folder), folder);
  }
  assert.equal(onPathOf("claude", env.PATH), null, "Install must find no claude");
  assert.equal(onPathOf("gh", env.PATH), null, "Install must find no gh");
  assert.ok(onPathOf("git", env.PATH) !== null, "the clone needs git");
  for (const name of OPENER_NAMES) {
    assert.equal(onPathOf(name, env.PATH), join(site.bin, name), name);
  }
  assert.equal(env.BROWSER, join(site.bin, "xdg-open"));
  assert.equal(readFileSync(env.SHELL, "utf8"), PLAIN_SHELL);
  assert.equal(env.DISABLE_AUTOUPDATER, "1");
  for (const name of HARNESS_SECRETS) {
    assert.ok(name in env && env[name] === undefined, `${name} is taken away`);
  }
  assert.throws(() => p5Env(p5Site("/home/someone/x"), { realPath: "/usr/bin", realHome: "/home/someone" }), /inside the real HOME/, "a root in the user's home is no throwaway machine");
});

test("the P5 try's scenario: no store (the first launch), no fake GitHub or installer, no WSL, the real tools logged; it refuses to start without its mode", (t) => {
  const root = mkdtempSync(join(tmpdir(), "jarvis-p5-root-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const made = acceptanceP5(p5Dir(t, { repo: "acme/demo" }), { root, mode: "p5" });
  assert.equal(made.store, undefined, "an empty data folder: the first launch");
  assert.equal(made.realTools, true);
  assert.equal(made.root, root);
  assert.doesNotMatch(made.engineArgs, /--github-url|--install-base|--write-guard/);
  const wsl = /--wsl-program (\S+)/.exec(made.engineArgs)?.[1];
  assert.ok(wsl && !existsSync(wsl), "no WSL distro is ever listed or booted");
  assert.equal(made.env.HOME, p5Site(root).home);
  assert.throws(() => acceptanceP5(p5Dir(t, { repo: "acme/demo" }), { root, mode: undefined }), /JARVIS_ACCEPTANCE=p5/);
  assert.throws(() => acceptanceP5(p5Dir(t, { repo: "nope" }), { root, mode: "p5" }), /owner\/name/);
  assert.equal(typeof SCENARIOS["acceptance-p5"], "function");
});

test("the P5 try's marked lines: one line each, the mark first, never a code that is the user's secret", () => {
  assert.equal(p5Marker("GITHUB-SIGN-IN", { code: "ABCD-1234", url: "https://github.com/login/device" }), `${P5_MARK} GITHUB-SIGN-IN code=ABCD-1234 url=https://github.com/login/device`);
  assert.equal(p5Marker("CLAUDE-SIGN-IN", { url: "https://claude.ai/oauth/authorize?a=1", "code-file": "/r/claude-code.txt" }), `${P5_MARK} CLAUDE-SIGN-IN url=https://claude.ai/oauth/authorize?a=1 code-file=/r/claude-code.txt`);
  assert.throws(() => p5Marker("CLAUDE-SIGN-IN", { url: "a\nb" }), /one line/);
  assert.throws(() => p5Marker("X", { code: "a b" }), /one line/);
});

test("the Claude code the controller writes is its first line, trimmed; an empty or missing file is no code yet", () => {
  assert.equal(claudeCodeOf("abc#def\n"), "abc#def");
  assert.equal(claudeCodeOf("  abc#def  \r\nmore"), "abc#def");
  assert.equal(claudeCodeOf(""), null);
  assert.equal(claudeCodeOf("\n"), null);
  assert.equal(claudeCodeOf(null), null);
});

test("the P5 record: a table of every check, PASS, FAIL or NOT PROVEN with its evidence, and no check left out", () => {
  const record = p5Record([
    { check: "B1 throwaway machine", result: "PASS", evidence: "HOME under the root" },
    { check: "B2 Install Claude Code", result: "FAIL", evidence: "row: a | b" },
  ]);
  assert.match(record, /^# The P5 try/m);
  assert.match(record, /^\| B1 throwaway machine \| PASS \| HOME under the root \|$/m);
  assert.match(record, /^\| B2 Install Claude Code \| FAIL \| row: a \\\| b \|$/m, "a bar in the evidence is escaped");
  assert.throws(() => p5Record([{ check: "x", result: "MAYBE", evidence: "" }]), /PASS, FAIL or NOT PROVEN/);
});

test("a scenario's Setup rows hold no row that moved into the flows (user-flow P4): such a row throws, naming the flows doc", () => {
  for (const row of ["mergeMethod", "mergeAsk", "planWhen", "cherryPick", "design", "handOff", "instructions", "review"]) {
    assert.throws(() => confirmedRepos({ reviewers: { kind: "logins", logins: ["reviewer-a"] }, [row]: null }), new RegExp(`${row} moved into the flows`), row);
  }
  assert.equal(confirmedRepos({ checks: ["npm test"] })["acme/demo"].proposal.setup.checks[0], "npm test");
});

test("a ref names its Item by repository and number, whatever the case", () => {
  const items = { "acme-demo-51": { repo: "acme/demo", n: 51 }, "acme-api-51": { repo: "acme/api", n: 51 } };
  assert.equal(itemOfRef(items, "acme/demo#51"), "acme-demo-51");
  assert.equal(itemOfRef(items, "Acme/API#51"), "acme-api-51");
  assert.equal(itemOfRef(items, "acme/demo#52"), null);
});

test("the flows scenario: the batches board, the flows set of the fake claude, acme/demo on the test Setup and no flows doc (P4 Task 19)", () => {
  const scenario = SCENARIOS.flows;
  assert.equal(githubFixtures(scenario), join(FIXTURES, "github-batches"));
  const made = scenario({ githubUrl: "http://127.0.0.1:1", claudePath: "/bin/false", ghPath: "/bin/false", cloneRoots: [] });
  assert.equal(made.claudeFolder, "claude-flows");
  assert.equal(made.engineArgs, "--github-url http://127.0.0.1:1");
  const store = JSON.parse(made.store);
  assert.deepEqual(store.inbox, {}, "every flow is the built-in one");
  assert.deepEqual(store.hud.repos["acme/demo"].proposal.setup.reviewers, { kind: "logins", logins: ["reviewer-a"] });
  // A dev server, so Feature's QA asks and Quick fix's (off) shows (Task 6 m6).
  assert.equal(store.hud.repos["acme/demo"].proposal.setup.devServer.port, FLOWS_DEV_PORT);
  for (const name of ["gh-51", "gh-52-cause", "gh-demo-req-1", "gh-70"]) {
    assert.equal(existsSync(join(FIXTURES, "claude-flows", "workers", `${name}.json`)), true, name);
  }
});

test("the old-store-p3 store: schema-8-flows.json on this machine, each live session the one the scenario started", () => {
  const text = readFileSync(join(FIXTURES, "stores", "schema-8-flows.json"), "utf8");
  const ctx = { claudePath: "/here/claude", ghPath: "/here/gh", cloneRoots: ["/here/clones"] };
  const at = "2026-11-27T10:00:00.000Z";
  const store = JSON.parse(oldStoreP3(text, ctx, { "acme-demo-17": { id: "fake-1", sessionId: "s-1" }, "acme-demo-20": { id: "fake-2", sessionId: "s-2" } }, at));
  assert.equal(store.schema, 8);
  assert.deepEqual(
    { claudePath: store.hosts[0].settings.claudePath, ghPath: store.hosts[0].settings.ghPath, cloneRoots: store.hosts[0].settings.cloneRoots },
    ctx,
  );
  assert.deepEqual([store.hud.items["acme-demo-17"].worker.id, store.hud.items["acme-demo-17"].worker.sessionId], ["fake-1", "s-1"]);
  assert.equal(store.hud.items["acme-demo-17"].route.tryBegan, at);
  assert.equal(store.hud.items["acme-demo-17"].stepAt, at);
  assert.deepEqual([store.hud.items["acme-demo-20"].worker.id, store.hud.items["acme-demo-20"].worker.role], ["fake-2", "cause"]);
  assert.equal(store.hud.items["acme-demo-20"].track, "hand-off", "the engine migrates it, not the scenario");
});

test("the plan, review and permission spec's flows: a plan always and the Claude reviewer plus the command reviewer, in every code flow, over the layer's own steps", () => {
  const base = withStep(flowLayer(), "implement", { instructions: "Keep it small." });
  const layer = p2Flows(base, { reviewer: ["/n", "/r.mjs"] });
  for (const flow of CODE_FLOWS) {
    const steps = layer.flows[flow].steps;
    assert.deepEqual(steps.plan.runWhen, { kind: "always" }, flow);
    assert.deepEqual(steps.review.options, {
      kind: "review",
      reviewers: [
        { kind: "claude", class: null, effort: null },
        { kind: "command", preset: "custom", argv: ["/n", "/r.mjs"] },
      ],
      blocksOn: ["critical", "important"],
      fixRounds: 2,
      focus: null,
    });
    assert.equal(steps.implement.instructions, "Keep it small.", flow);
  }
});

test("the e2e app polls the fake GitHub every few seconds (--github-poll-floor), except the prs spec, which keeps the real minute", () => {
  const fake = "http://127.0.0.1:4321";
  const args = `--seed /x/working.json --github-url ${fake}`;
  assert.equal(withShortPoll("flows", args, fake), `${args} --github-poll-floor 3`);
  assert.equal(withShortPoll("flows", `--write-guard --github-url ${fake}`, fake), `--write-guard --github-url ${fake} --github-poll-floor 3`);
  assert.equal(withShortPoll("prs", args, fake), args, "prs keeps the real floor (Review Focus 2)");
});

test("the short poll floor reaches only an engine on the fake GitHub: no URL, the reviewer proxy or no args at all take none", () => {
  const fake = "http://127.0.0.1:4321";
  assert.equal(withShortPoll("seeded", "--protocol 1", fake), "--protocol 1");
  assert.equal(withShortPoll("seeded", "", fake), "");
  assert.equal(withShortPoll("seeded", undefined, fake), undefined);
  const viaProxy = "--write-guard --github-url http://127.0.0.1:9999";
  assert.equal(withShortPoll("acceptance-merge", viaProxy, fake), viaProxy, "the proxy fronts the real GitHub");
  assert.equal(withShortPoll("seeded", `--github-url ${fake}0`, fake), `--github-url ${fake}0`, "another port is another server");
});

test("every scenario that names the fake GitHub gets the short floor except prs", () => {
  const ctx = { githubUrl: "http://127.0.0.1:4321", proxyUrl: "http://127.0.0.1:9999", claudeConfig: "/c", dir: "/d", claudePath: "/claude", ghPath: "/gh", cloneRoots: [], repoRoots: {} };
  const floored = [];
  for (const [name, chosen] of Object.entries(SCENARIOS)) {
    let made;
    try {
      made = typeof chosen === "function" ? chosen(ctx) : chosen;
    } catch {
      continue; // a scenario that needs a real session's files is covered by its own test
    }
    const args = made?.engineArgs;
    if (typeof args === "string" && args.includes(`--github-url ${ctx.githubUrl}`)) {
      const got = withShortPoll(name, args, ctx.githubUrl);
      assert.equal(got.includes("--github-poll-floor 3"), name !== "prs", name);
      floored.push(name);
    }
  }
  assert.ok(floored.includes("flows") && floored.includes("agents") && floored.includes("prs-guard") && floored.includes("repo-settings"), floored.join(","));
});

test("a scenario behind the reviewer proxy never gets the short floor, whatever URL its args name", () => {
  const ctx = { githubUrl: "http://127.0.0.1:4321", proxyUrl: "http://127.0.0.1:9999", claudeConfig: "/c", dir: "/d", claudePath: "/claude", ghPath: "/gh", cloneRoots: [], repoRoots: {} };
  const proxied = Object.entries(SCENARIOS).filter(([, chosen]) => typeof chosen === "function" && chosen.proxyUpstream);
  assert.ok(proxied.some(([name]) => name === "acceptance-merge"), "the merge try is the scenario behind the proxy");
  // The args are written here, not built by the scenario: the merge try's scenario reads the untracked
  // acceptance.local.json, which only the user's machine has (CI has none).
  for (const [name] of proxied) {
    for (const fakeUrl of [ctx.githubUrl, ctx.proxyUrl]) {
      const args = `--dev --github-url ${fakeUrl}`;
      assert.doesNotMatch(withShortPoll(name, args, fakeUrl, { behindProxy: true }), /--github-poll-floor/, `${name} at ${fakeUrl}`);
    }
  }
  assert.doesNotMatch(withShortPoll("flows", `--github-url ${ctx.githubUrl}`, ctx.githubUrl, { behindProxy: true }), /--github-poll-floor/);
});
