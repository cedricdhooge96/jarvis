// User-flow P1 Task 15: the setup flow end to end on the fakes. acme/demo is not connected when
// the Run starts (Ruling R13 seeds only the other specs' repositories): its first Item connects
// it, the engine reads its clone (a package with a lock file, `SETUP_CLONE_FILES`) and asks the
// setup card. Its Item waits HELD · SETUP until Looks right; then gh-41 works, its check fails
// once (a fix round to the same session), passes, and the engine pushes the checked commit to
// the clone's bare origin and opens the PR at the fake GitHub.
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { delimiter, join } from "node:path";
import { SETUP_CHECK_FAILS, SETUP_COMMIT } from "../scenarios.mjs";
import {
  answer,
  answerGate,
  bgStarts,
  fakeRecorded,
  history,
  readStore as store,
  resumes,
  iterationOf,
  newBatch,
  waitForItem,
  waitUntil,
} from "../support.mjs";

/** The board's one Todo Item (`fixtures/github-setup/`), its repository and its Worker. */
const ITEM = "acme-demo-41";
const REPO = "acme/demo";
const WORKER = "gh-41";

/** The setup card's id (`domain::setup_card`): one per repository. */
const CARD = "setup-acme--demo";

/** An Item's `next` while its repository's Setup is not confirmed (`domain::dispatch`). */
const WAITS_FOR_THE_SETUP = "waits for the repository's setup";

/** The branch the fake `claude`'s `--worktree gh-41` makes in the clone, which the engine pushes. */
const BRANCH = `worktree-${WORKER}`;

/** The commit as gh-41's `READY:` lines name it (`fixtures/claude-setup/workers/gh-41.json`), and the engine's lines after them. */
const SHA = SETUP_COMMIT.slice(0, 7);

/** acme/demo's clone of this session (`wdio.conf.mjs`'s site). */
function demoClone() {
  return join(JSON.parse(process.env.JARVIS_E2E_CLONE_ROOTS)[REPO], "demo");
}

/** The commit the bare repository the clone pushes to holds at `ref`; null when it has none. */
function originAt(ref) {
  const bare = execFileSync("git", ["config", "remote.origin.pushurl"], { cwd: demoClone() }).toString().trim();
  try {
    return execFileSync("git", ["--git-dir", bare, "rev-parse", "--verify", "-q", ref], { stdio: "pipe" }).toString().trim();
  } catch {
    return null;
  }
}

/** Whether `npm` is on the app's `PATH`, the one the setup scenario's shell hands the helper's checks. */
function npmOnPath() {
  return (process.env.PATH ?? "").split(delimiter).some((folder) => folder !== "" && existsSync(join(folder, "npm")));
}

/** Waits until `check` holds, its timeout's error naming `what` and the Item's history lines. */
function waitWithHistory(check, what, timeout = 60_000) {
  return waitUntil(check, { timeout, message: what }).catch((error) => {
    throw new Error(`${error.message}; ${ITEM}'s history: ${JSON.stringify(history(ITEM))}`);
  });
}

/** The `[data-word, data-sub]` of `item`'s cell (the parent of its hex, as `recordCellLooks` reads it); null with no cell. */
function cellLook(item) {
  return browser.execute((id) => {
    const cell = document.querySelector(`[data-testid='hex-${id}']`)?.parentElement;
    return cell ? [cell.getAttribute("data-word"), cell.getAttribute("data-sub")] : null;
  }, item);
}

/** Waits until `item`'s cell shows `word` and `sub` (null: none). */
function waitForLook(item, word, sub) {
  return waitUntil(
    async () => {
      const look = await cellLook(item);
      return look?.[0] === word && look?.[1] === sub && look;
    },
    { timeout: 30_000, message: `${item}'s cell ${word}${sub ? ` · ${sub}` : ""}` },
  ).catch(async (error) => {
    throw new Error(`${error.message}; it shows ${JSON.stringify(await cellLook(item))}`);
  });
}

/** The setup card's rows as the HUD shows them: each row's label, value and source chip (`data-source`). */
function cardRows(id) {
  return browser.execute((card) => {
    const terms = document.querySelectorAll(`${card} [data-part='setup-rows'] dt`);
    return Array.from(terms, (term) => {
      const value = term.nextElementSibling;
      return {
        label: term.textContent.trim(),
        value: (value?.querySelector("[data-part='value']") ?? value)?.textContent.trim() ?? null,
        source: value?.querySelector("[data-part='source']")?.getAttribute("data-source") ?? null,
      };
    });
  }, `[data-testid='question-${id}']`);
}

describe("The setup flow on the fakes: the setup card, HELD · SETUP, Looks right, a check's fix round, the engine's push and PR (user-flow P1)", () => {
  it("a Run on acme/7 connects acme/demo by its Item and asks its setup card: Install and Checks found in the clone's files", async () => {
    // The checks run `npm ci` and `npm run test` on this PATH (the scenario's `SHELL`): a runner
    // without npm would block the Item at "checks did not run", far from the cause.
    if (!npmOnPath()) {
      throw new Error("the e2e runner has no npm on its PATH: the setup spec's checks run `npm ci` (CI: actions/setup-node in the e2e-app job)");
    }
    expect(store().hud.repos?.[REPO]).toBeUndefined();

    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });

    const question = await waitUntil(() => store().hud.questions?.[CARD], { message: `the setup card ${CARD}` });
    expect(question.kind).toBe("choice");
    expect(question.options[0]).toBe("Looks right");
    expect(store().hud.repos[REPO].state).toBe("proposed");
    await expect($(`[data-testid='question-${CARD}']`)).toBeDisplayed();
    const rows = await cardRows(CARD);
    expect(rows.find((row) => row.label === "Install")).toEqual({ label: "Install", value: "npm ci", source: "found" });
    expect(rows.find((row) => row.label === "Checks")).toEqual({ label: "Checks", value: "npm run test", source: "found" });
  });

  it("the gate's Yes holds acme-demo-41 for the setup: its cell is HELD · SETUP and no Worker starts", async () => {
    expect((await answerGate("start")).note).toBeNull();

    const item = await waitForItem(ITEM, (candidate) => candidate.next === WAITS_FOR_THE_SETUP, {
      message: `${ITEM} held for the setup`,
    });
    expect(item.worker ?? null).toBeNull();
    await waitForLook(ITEM, "HELD", "SETUP");
    expect(bgStarts(WORKER)).toHaveLength(0);
  });

  it("Looks right confirms acme/demo and starts gh-41 in its worktree", async () => {
    expect((await answer(CARD, "Looks right")).note).toBeNull();

    await waitUntil(() => store().hud.repos[REPO].state === "confirmed", { message: `${REPO} confirmed` });
    await waitForItem(ITEM, (candidate) => typeof candidate.worker?.id === "string", { message: `${ITEM}'s Worker` });
    expect(history(ITEM).some((line) => line.startsWith(`worker ${WORKER} started`))).toBe(true);
    expect(bgStarts(WORKER)).toHaveLength(1);
  });

  it("gh-41's READY: runs the install and the check, which fails once: a fix round to gh-41 with the check's last lines", async () => {
    await waitWithHistory(() => history(ITEM).includes("check failed: npm run test (round 1)"), `${ITEM}'s failed check`);
    expect(history(ITEM)).toContain(`ready at ${SHA}`);

    const relays = await waitWithHistory(() => resumes(WORKER).length >= 1 && resumes(WORKER), `${WORKER}'s fix round`, 20_000);
    expect(relays[0].stdin.startsWith(`fix: the check \`npm run test\` failed at ${SHA} (exit 1).`)).toBe(true);
    expect(relays[0].stdin).toContain(SETUP_CHECK_FAILS);
    expect(bgStarts(WORKER)).toHaveLength(1);
  });

  it("its READY: again: the checks pass, the engine pushes the checked commit to the bare origin and opens the PR; the cell is PR · CI", async () => {
    await waitWithHistory(() => store().hud.items[ITEM]?.class === "in-review", `${ITEM} in review`);
    const item = store().hud.items[ITEM];

    // The fix round's reply is the history's line (Ruling 2B-P15), its `READY:` the checks' run again.
    expect(history(ITEM)).toContain(`${WORKER}: READY: ${SHA}`);
    expect(history(ITEM)).toContain(`checks passed at ${SHA}`);
    expect(history(ITEM).filter((line) => line.startsWith("check failed: "))).toHaveLength(1);
    expect(history(ITEM)).toContain(`pushed ${BRANCH} at ${SETUP_COMMIT.slice(0, 12)}`);
    // The push sends the commit the checks passed on (Ruling R35) to the clone's push URL.
    expect(originAt(`refs/heads/${BRANCH}`)).toBe(SETUP_COMMIT);

    const number = item.pr?.number;
    expect(history(ITEM)).toContain(`PR #${number} opened: https://github.com/${REPO}/pull/${number}`);
    const { mutations } = await fakeRecorded();
    const creates = mutations.filter((mutation) => mutation.operationName === "CreatePullRequest");
    expect(creates).toHaveLength(1);
    const { headRefName, baseRefName, draft, body } = creates[0].variables;
    expect([headRefName, baseRefName, draft]).toEqual([BRANCH, "main", false]);
    expect(body).toContain("Closes #41");
    expect(resumes(WORKER)).toHaveLength(1);
    expect(bgStarts(WORKER)).toHaveLength(1);

    await waitForLook(ITEM, "PR · CI", null);
  });
});
