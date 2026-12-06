import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, readlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { BATCHES_CHECK_LOG } from "../scenarios.mjs";
import {
  answer,
  batchOf,
  fakeScenario,
  history,
  openSettings,
  pressStart,
  readStore as store,
  relaunchEngine,
  select,
  sendNewBatch,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
} from "../support.mjs";

/**
 * The bounded-resources acceptance check on the fakes (plan `docs/plans/2026-12-04-bounded-resources-plan.md`, Task 17;
 * on demand: `JARVIS_ACCEPTANCE=resources`). One batch of six Items runs to its end on this machine, by three kinds of
 * end: four merged through MERGE? in the app, one merged on GitHub outside the app, one whose issue is closed. Then
 * nothing Jarvis made is left: no session, no worktree, no process in a worktree, no fake Worker; after an engine
 * restart, the sweep's report on the resource panel (Settings › Machines › Resources) shows no leftover. The numbers
 * (`ps`, `df`, `free`, before and after) go to `target/acceptance/resources.md` (gitignored).
 */

const REPO = "acme/demo";
const MERGED_IN_APP = [51, 52, 61, 62];
const MERGED_ON_GITHUB = 63;
const ISSUE_CLOSED = 70;
const ALL = [...MERGED_IN_APP, MERGED_ON_GITHUB, ISSUE_CLOSED];
const itemOf = (n) => `acme-demo-${n}`;

/** A green CI rollup on a PR's head, as `batches.e2e.mjs` sets one. */
const GREEN = {
  state: "SUCCESS",
  contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "SUCCESS" }] },
};

/** How long a change on GitHub may wait for the next probe (the e2e app polls every 3 s), and its read. */
const PROBE_WAIT = 150_000;

const RECORD = fileURLToPath(new URL("../../target/acceptance/resources.md", import.meta.url));

/** The Check's runs: one working folder per line, a Worker's worktree (`scenarios.mjs`' batches Check). */
function checkRunsOf(name) {
  const log = join(process.env.JARVIS_E2E_SCENARIO_DIR, BATCHES_CHECK_LOG);
  const lines = existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : [];
  return lines.filter((cwd) => cwd.endsWith(`/${name}`));
}

/** Every process of this user: pid, argv and working folder (null when it cannot be read). */
function processes() {
  return readdirSync("/proc")
    .filter((entry) => /^\d+$/.test(entry))
    .flatMap((pid) => {
      try {
        const argv = readFileSync(`/proc/${pid}/cmdline`, "utf8").split("\0").filter(Boolean);
        let cwd = null;
        try {
          cwd = readlinkSync(`/proc/${pid}/cwd`);
        } catch {
          // Another user's process, or it ended.
        }
        return argv.length === 0 ? [] : [{ pid: Number(pid), argv, cwd }];
      } catch {
        return [];
      }
    });
}

/** The clone roots of the local machine, as the store names them. */
function cloneRoots() {
  return (store().hosts ?? []).flatMap((host) => host.settings?.cloneRoots ?? []);
}

/** Every `.claude/worktrees/<name>` folder under the clone roots. */
function worktreeFolders() {
  return cloneRoots().flatMap((root) =>
    (existsSync(root) ? readdirSync(root) : []).flatMap((clone) => {
      const folder = join(root, clone, ".claude", "worktrees");
      return existsSync(folder) ? readdirSync(folder).map((name) => join(folder, name)) : [];
    }),
  );
}

/**
 * The processes the run left behind: a fake Worker (`fake-claude __play`), a process whose working folder is in a
 * Worker's worktree or a removed folder, or a Check run. The app, its engine and its helper are not counted.
 */
function leftBehind(known) {
  return processes().filter(({ pid, argv, cwd }) => {
    if (known.has(pid) || pid === process.pid) {
      return false;
    }
    const worker = argv.some((arg) => arg.endsWith("fake-claude")) && argv.includes("__play");
    const inWorktree = cwd !== null && (cwd.includes("/.claude/worktrees/") || cwd.endsWith(" (deleted)"));
    const check = argv.some((arg) => arg.endsWith("/check.mjs"));
    return worker || inWorktree || check;
  });
}

/** `df` (bytes used and free) of the scenario's filesystem, and `free` (bytes of memory used and available). */
function room() {
  const df = execFileSync("df", ["-B1", "--output=used,avail", process.env.JARVIS_E2E_SCENARIO_DIR], { encoding: "utf8" }).trim().split("\n").at(-1).trim().split(/\s+/).map(Number);
  const mem = execFileSync("free", ["-b"], { encoding: "utf8" }).split("\n").find((line) => line.startsWith("Mem:")).trim().split(/\s+/);
  return { diskUsed: df[0], diskFree: df[1], memUsed: Number(mem[2]), memAvailable: Number(mem[6]) };
}

const mb = (bytes) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/** The resource panel's groups for each machine: `{ machine: { group: lines } }`, read from the page. */
function panelGroups() {
  return browser.execute(() =>
    Object.fromEntries(
      [...document.querySelectorAll("[data-part='resource-machine']")].map((machine) => [
        machine.dataset.machine,
        Object.fromEntries(
          [...machine.querySelectorAll("[data-group]")].map((group) => [group.dataset.group, [...group.querySelectorAll("[data-line]")].map((line) => line.textContent.trim())]),
        ),
      ]),
    ),
  );
}

/**
 * Moves PR `n`'s head on the fake GitHub to the commit in its Worker's worktree, as a real push leaves it (the fake
 * opens a PR on a made-up oid, which the clean up could not read in the worktree), and waits until the engine read it.
 */
async function pushRealHead(n) {
  const { pr } = store().hud.items[itemOf(n)];
  const [worktree] = checkRunsOf(`gh-${n}`);
  const head = execFileSync("git", ["-C", worktree, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  await fakeScenario({ control: "pushHead", repo: REPO, number: pr.number, oid: head });
  await waitForItem(itemOf(n), (item) => item.pr?.head === head, { timeout: PROBE_WAIT, message: `the engine reads #${n}'s head ${head}` });
  return pr;
}

describe("bounded resources: six Items to their ends leave nothing behind", () => {
  const start = { pids: new Set(), room: null, at: null };
  const record = { endings: {}, after: null, leftBehind: [], worktrees: [], panel: null, read: null };
  let batch;

  before(() => {
    start.pids = new Set(processes().map(({ pid }) => pid));
    start.room = room();
    start.at = new Date().toISOString();
  });

  after(() => {
    mkdirSync(join(RECORD, ".."), { recursive: true });
    const lines = [
      "# Bounded resources: the automated check on the fakes",
      "",
      `Run at ${start.at}; spec \`e2e-app/specs/acceptance-resources.e2e.mjs\` (\`JARVIS_ACCEPTANCE=resources\`).`,
      "",
      "## Endings",
      "",
      ...ALL.map((n) => `- #${n}: ${record.endings[n] ?? "(not reached)"}`),
      "",
      "## Room",
      "",
      "| | disk used | disk free | memory used | memory available |",
      "|---|---|---|---|---|",
      `| before | ${mb(start.room.diskUsed)} | ${mb(start.room.diskFree)} | ${mb(start.room.memUsed)} | ${mb(start.room.memAvailable)} |`,
      record.after ? `| after | ${mb(record.after.diskUsed)} | ${mb(record.after.diskFree)} | ${mb(record.after.memUsed)} | ${mb(record.after.memAvailable)} |` : "| after | (not reached) | | | |",
      "",
      "## Left behind",
      "",
      `- Processes: ${record.leftBehind.length === 0 ? "none" : ""}`,
      ...record.leftBehind.map(({ pid, argv, cwd }) => `  - ${pid} \`${argv.join(" ")}\` in \`${cwd}\``),
      `- Worktree folders: ${record.worktrees.length === 0 ? "none" : record.worktrees.join(", ")}`,
      "",
      "## The Items' last lines, the open cards and the records",
      "",
      "```json",
      JSON.stringify({ histories: record.histories, questions: record.questions, records: record.records }, null, 2),
      "```",
      "",
      "## The resource panel after the restart",
      "",
      `Read: ${record.read ?? "(not reached)"}`,
      "",
      "```json",
      JSON.stringify(record.panel, null, 2),
      "```",
      "",
    ];
    writeFileSync(RECORD, lines.join("\n"));
  });

  it("a list batch of six starts, and each Item reaches its PR", async function () {
    this.timeout(300_000);
    const doc = await sendNewBatch({ type: "list", refs: ALL.map((n) => `${REPO}#${n}`) });
    batch = doc.batch;
    const card = await waitForGate({ batch, timeout: 120_000 });
    await pressStart(card, "start");
    for (const n of ALL) {
      await waitForItem(itemOf(n), (item) => item.class === "in-review" && item.pr?.number, { timeout: 240_000, message: `#${n}'s PR` }).catch((error) => {
        throw new Error(`${error.message}; #${n}: ${JSON.stringify(store().hud.items[itemOf(n)]?.next ?? null)} ${JSON.stringify(history(itemOf(n)).slice(-5))}`);
      });
    }
  });

  it("four merge through MERGE? in the app", async function () {
    this.timeout(MERGED_IN_APP.length * (PROBE_WAIT + 60_000));
    for (const n of MERGED_IN_APP) {
      const { pr } = store().hud.items[itemOf(n)];
      const [worktree] = checkRunsOf(`gh-${n}`);
      const head = execFileSync("git", ["-C", worktree, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
      await fakeScenario({ control: "pushHead", repo: REPO, number: pr.number, oid: head });
      await fakeScenario({ control: "setChecks", repo: REPO, number: pr.number, rollup: GREEN });
      await fakeScenario({ control: "addReview", repo: REPO, number: pr.number, login: "reviewer-a", state: "APPROVED" });
      await fakeScenario({ control: "setMergeable", repo: REPO, number: pr.number, value: "MERGEABLE" });
    }
    for (const n of MERGED_IN_APP) {
      const item = itemOf(n);
      const [id] = await waitUntil(() => Object.entries(store().hud.questions).find(([qid]) => qid.startsWith(`merge-${item}-`)), { timeout: PROBE_WAIT, message: `#${n}'s MERGE? card` });
      await select(item);
      await $(`[data-testid='question-${id}']`).waitForExist();
      await answer(id, "Merge now");
      await waitForItem(item, (found) => found.class === "done", { timeout: 60_000, message: `#${n} merged` });
      record.endings[n] = "merged in the app (MERGE? → Merge now)";
    }
  });

  it("one is merged on GitHub outside the app", async function () {
    this.timeout(2 * PROBE_WAIT + 60_000);
    const item = itemOf(MERGED_ON_GITHUB);
    const pr = await pushRealHead(MERGED_ON_GITHUB);
    await fakeScenario({ control: "mergePr", repo: REPO, number: pr.number });
    await waitForItem(item, (found) => found.class === "done", { timeout: PROBE_WAIT, message: `#${MERGED_ON_GITHUB} done after its merge on GitHub` }).catch((error) => {
      throw new Error(`${error.message}; ${JSON.stringify(store().hud.items[item]?.next ?? null)} ${JSON.stringify(history(item).slice(-5))}`);
    });
    record.endings[MERGED_ON_GITHUB] = "merged on GitHub outside the app";
  });

  it("one ends when its issue is closed", async function () {
    this.timeout(2 * PROBE_WAIT + 60_000);
    const item = itemOf(ISSUE_CLOSED);
    await pushRealHead(ISSUE_CLOSED);
    await fakeScenario({ control: "editIssue", key: `${REPO}#${ISSUE_CLOSED}`, edit: { state: "CLOSED" } });
    const ended = await waitForItem(item, (found) => ["done", "skipped"].includes(found.class), { timeout: PROBE_WAIT, message: `#${ISSUE_CLOSED} ended after its issue closed` }).catch((error) => {
      throw new Error(`${error.message}; ${JSON.stringify(store().hud.items[item]?.next ?? null)} ${JSON.stringify(history(item).slice(-5))}; questions ${JSON.stringify(Object.keys(store().hud.questions))}`);
    });
    record.endings[ISSUE_CLOSED] = `issue closed on GitHub (${ended.class})`;
  });

  it("the batch ends, and nothing Jarvis made is left: no fake Worker, no process in a worktree, no worktree", async function () {
    this.timeout(180_000);
    await waitUntil(() => batchOf(batch)?.state === "done", { timeout: 120_000, message: `${batch} done` }).catch((error) => {
      throw new Error(`${error.message}; ${JSON.stringify(batchOf(batch))}`);
    });
    // The clean up of the last end runs after its line: give it the time a `claude rm` and a `git worktree remove` take.
    await waitUntil(() => leftBehind(start.pids).length === 0 && worktreeFolders().length === 0, { timeout: 60_000, message: "the run's processes and worktrees gone" }).catch(() => {});
    record.histories = Object.fromEntries(ALL.map((n) => [n, history(itemOf(n)).slice(-6)]));
    record.questions = Object.entries(store().hud.questions ?? {}).map(([id, question]) => `${id}: ${question.kind} ${JSON.stringify(question.options ?? null)}`);
    record.records = store().hud.sessionLogs ?? store().sessionLogs ?? null;
    record.leftBehind = leftBehind(start.pids);
    record.worktrees = worktreeFolders();
    record.after = room();
    expect(record.leftBehind).toEqual([]);
    expect(record.worktrees).toEqual([]);
  });

  it("after an engine restart, the sweep's report on the resource panel shows no leftover, session, worktree or process", async function () {
    this.timeout(180_000);
    await relaunchEngine();
    await openSettings("hosts");
    await browser.execute(() => {
      const radio = [...document.querySelectorAll("[data-part='machines-view'] [role='radio']")].find((each) => each.textContent.trim() === "Resources");
      radio?.click();
    });
    await waitInPage(() => document.querySelector("[data-part='resource-machine'] [data-group='leftovers']") !== null, [], { timeout: 120_000, message: "the sweep's report on the panel" });
    record.read = await browser.execute(() => document.querySelector("[data-part='resources-read']")?.textContent ?? null);
    record.panel = await panelGroups();
    for (const [machine, groups] of Object.entries(record.panel)) {
      for (const group of ["leftovers", "unnamed", "sessions", "worktrees", "processes"]) {
        expect({ machine, group, lines: groups[group] ?? [] }).toEqual({ machine, group, lines: [] });
      }
    }
  });
});
