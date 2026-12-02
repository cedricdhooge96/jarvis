import { readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { connect } from "node:net";
import { join } from "node:path";
import { SSH_ALIAS, SSH_QA_PORT, sshSite } from "../scenarios.mjs";
import {
  answer,
  answerText,
  argvOf,
  bgStarts,
  closeSettings,
  engineLogLines,
  history,
  isAlive,
  openAddSsh,
  openHost,
  openSettings,
  passQa,
  readStore as store,
  select,
  iterationOf,
  newBatch,
  typeOver,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
  pressStart,
} from "../support.mjs";

/** The machine the scenario built behind the alias (`scenarios.mjs`'s `sshSite`). */
const SITE = sshSite(process.env.JARVIS_E2E_SCENARIO_DIR);

/** acme-demo-17's rating Questions and the options the spec picks (`fixtures/claude/acme-demo-17.json`). */
const RATING_ANSWERS = [
  ["acme-demo-17-1", "Keep them"],
  ["acme-demo-17-2", "UTC"],
];

/** The QA address the spec sets on the ssh host (spec §4.8): one word of `[A-Za-z0-9.-]`. */
const QA_ADDRESS = "acme-box.lan";

/** The `QA:` link gh-17 writes (`fixtures/claude-ssh/workers/gh-17.json`). */
const QA_URL = `http://127.0.0.1:${SSH_QA_PORT}/audit`;

/**
 * A QA tunnel's argv after `ssh`, verbatim (spec §4.8, `host::ssh::tunnel_args`): the launcher's
 * options, then `ControlPath=none`, `ExitOnForwardFailure`, the forward, the alias after `--` and
 * the remote `cat`.
 */
const TUNNEL_ARGV = [
  "-T",
  "-o",
  "BatchMode=yes",
  "-o",
  "ServerAliveInterval=15",
  "-o",
  "ServerAliveCountMax=3",
  "-o",
  "ConnectTimeout=20",
  "-o",
  "StrictHostKeyChecking=accept-new",
  "-o",
  "ControlPath=none",
  "-o",
  "ExitOnForwardFailure=yes",
  "-L",
  `${SSH_QA_PORT}:127.0.0.1:${SSH_QA_PORT}`,
  "--",
  SSH_ALIAS,
  "cat",
].join(" ");

/** The engine's "reconciled the host's Workers" lines for acme-box (`work::workers::poll`): one per connection. */
function reconcileLines() {
  return engineLogLines().filter((line) => line.includes("reconciled the host's Workers") && line.includes(`host=${SSH_ALIAS}`));
}

/** The ssh host's row in Settings' Hosts section. */
function sshRow() {
  return $(`[data-part='hosts'] [data-host='${SSH_ALIAS}']`);
}

/** The live processes whose argv passes `check`. */
function processesWith(check) {
  return readdirSync("/proc")
    .filter((name) => /^\d+$/.test(name))
    .map(Number)
    .filter((pid) => isAlive(pid) && check(argvOf(pid)));
}

/** The helper the engine runs behind the alias: the installed build as `host --login-env`. */
function sshHelpers() {
  return processesWith((argv) => argv[0] === SITE.helper && argv[1] === "host");
}

/** The stub `ssh`s that hold the QA tunnel open: their argv names `-L`. */
function tunnels() {
  return processesWith((argv) => argv.includes("-L") && argv.includes(`${SSH_QA_PORT}:127.0.0.1:${SSH_QA_PORT}`));
}

/** The stub's tunnel lines (`STUB_SSH_LOG`): one argv per tunnel it opened. */
function tunnelLog() {
  try {
    return readFileSync(SITE.log, "utf8").split("\n").filter(Boolean);
  } catch {
    return [];
  }
}

/** The dev servers started in acme/demo's clone on the host, oldest first: the pids `server.mjs` appends to `served.pids`. */
function servedPids() {
  try {
    return readFileSync(join(SITE.clone, "served.pids"), "utf8").split("\n").filter(Boolean).map(Number);
  } catch {
    return [];
  }
}

/** Whether something listens on `127.0.0.1:<port>`. */
function listening(port) {
  return new Promise((done) => {
    const socket = connect(port, "127.0.0.1");
    socket.once("connect", () => {
      socket.end();
      done(true);
    });
    socket.once("error", () => done(false));
  });
}

/** The ssh clone, as the trust key names it: its canonical path. */
function sshClone() {
  return realpathSync(SITE.clone);
}

/** The session's `claude` config `.claude.json` (`wdio.conf.mjs`), parsed: the ssh helper's too. */
function claudeSettings() {
  return JSON.parse(readFileSync(join(process.env.JARVIS_E2E_CLAUDE_CONFIG, ".claude.json"), "utf8"));
}

/** The open Questions of `kind` on Item `item`, as `[id, question]`. */
function openQuestions(kind, item) {
  const answered = new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
  return Object.entries(store().hud.questions ?? {}).filter(([id, question]) => question.kind === kind && question.item === item && !answered.has(id));
}

/** Waits for the one open Question of `kind` on Item `item`, and resolves with `[id, question]`. */
function waitForQuestion(kind, item, { timeout = 60_000 } = {}) {
  return waitUntil(() => openQuestions(kind, item).length === 1 && openQuestions(kind, item)[0], { timeout, message: `the ${kind} Question on ${item}` });
}

/**
 * Starts recording, in the page, every text the ssh host's state shows in Settings (a
 * MutationObserver, as `recordLiveNotices` records the notice): an `unreachable` that lasts the
 * 5 s of the first retry is seen however slow the driver polls.
 */
function recordHostStates() {
  return browser.execute((alias) => {
    const seen = [];
    window.__e2eHostStates = seen;
    const note = () => {
      // The state's words, and the reason the card shows under them when it has one.
      const card = document.querySelector(`[data-host='${alias}']`);
      const state = card?.querySelector("[data-part='host-state']")?.textContent ?? "";
      const reason = card?.querySelector("[data-part='host-reason']")?.textContent ?? "";
      const text = reason === "" ? state : `${state}: ${reason}`;
      if (seen.at(-1) !== text) {
        seen.push(text);
      }
    };
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, characterData: true });
    note();
  }, SSH_ALIAS);
}

/** The host state texts recorded so far, in order. */
function hostStates() {
  return browser.execute(() => [...window.__e2eHostStates]);
}

describe("an ssh host on the stub ssh: added through its test, a Worker there, a cut link, the QA tunnel, a QA address", () => {
  let workerId;
  let tunnelPid;

  it("Test installs the helper behind acme-box and passes; Add makes it a host that finds acme/demo's clone", async () => {
    await openSettings("hosts");
    await openAddSsh();
    await typeOver("[data-part='ssh-alias']", SSH_ALIAS);
    await $("[data-action='test-ssh']").click();

    // A first upload (the app's own engine, a debug build) takes a while.
    // "Passed." with no warning, "Passed with 1 warning: …." with some (a real host may lack a tool or a clone).
    await expect($("[data-part='test-verdict']")).toHaveText(/^Passed(\.| with \d+ warnings?: .+\.)$/i, { wait: 90_000 });
    const steps = await browser.execute(() => [...document.querySelectorAll("[data-part='test-step']")].map((step) => step.dataset.step));
    expect(steps).toEqual(expect.arrayContaining(["reach", "platform", "helper", "clock", "claude", "gh", "logins", "clones"]));
    // The real install path ran: the build the app holds for this machine is the helper there now.
    expect(statSync(SITE.helper).size).toBe(statSync(realpathSync(join(SITE.helpers, readdirSync(SITE.helpers)[0], "jarvis-engine"))).size);

    const add = await $("[data-action='add-ssh']");
    await expect(add).toBeEnabled();
    await add.click();
    await waitUntil(() => store().hosts.some((host) => host.name === SSH_ALIAS && host.kind.type === "ssh" && host.kind.alias === SSH_ALIAS), {
      message: `${SSH_ALIAS} in store.json`,
    });
    const row = await sshRow();
    // The state and the kind show in capitals: WebDriver's text is the rendered one.
    await expect(row.$("[data-part='host-state']")).toHaveText(/^connected$/i, { wait: 30_000 });
    await expect(row.$("[data-part='clones-found']")).toHaveText(/^1 clone found$/i, { wait: 30_000 });
    // The kind shows once, on the machine card's head (P5 Task 8, board 3.9): "acme-box · SSH".
    await expect($(`[data-part='hosts'] [data-machine='${SSH_ALIAS}']`)).toHaveText(/acme-box\s*·\s*SSH/i);
    await closeSettings();
  });

  it("a Run rates acme/demo's Items on acme-box, asks no trust card, and the gate's Yes writes its clone's trust there and starts gh-17 there with one --bg", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });

    expect(Object.values(store().hud.questions).filter((question) => question.question?.startsWith("Trust "))).toEqual([]);
    expect(claudeSettings().projects?.[sshClone()]?.hasTrustDialogAccepted).not.toBe(true);

    await select("acme-demo-17");
    for (const [id, option] of RATING_ANSWERS) {
      expect((await answer(id, option)).note).toBeNull();
    }
    await pressStart(await waitForGate(), "start");
    await waitUntil(() => claudeSettings().projects?.[sshClone()]?.hasTrustDialogAccepted === true, { message: "the trust key the ssh helper wrote at the Yes" });

    const item = await waitForItem("acme-demo-17", (candidate) => typeof candidate.worker?.id === "string", { message: "acme-demo-17's Worker" });
    expect(item.worker.host).toBe(SSH_ALIAS);
    workerId = item.worker.id;
    const starts = bgStarts("gh-17");
    expect(starts).toHaveLength(1);
    expect(realpathSync(starts[0].cwd)).toBe(sshClone());
  });

  it("the link cut while gh-17 waits on its Question: acme-box unreachable, then connected and reconciled again, gh-17 kept with no second --bg", async () => {
    // gh-17's first turn ends on a `QUESTION:`: it waits there, live, until the spec answers.
    const [asked] = await waitForQuestion("text", "acme-demo-17", { timeout: 90_000 });
    expect(store().hud.items["acme-demo-17"].worker).toMatchObject({ id: workerId, state: "blocked", host: SSH_ALIAS });
    const reconciles = reconcileLines().length;
    expect(reconciles).toBe(1);
    const [helper] = await waitUntil(() => sshHelpers().length === 1 && sshHelpers(), { message: "the one helper behind acme-box" });
    await openSettings("hosts");
    await recordHostStates();
    await expect((await sshRow()).$("[data-part='host-state']")).toHaveText(/^connected$/i);
    // The reconcile started acme/demo's dev server through this helper.
    const [server] = await waitUntil(() => servedPids().length === 1 && servedPids(), { message: "the dev server on acme-box" });

    // The cut as a real link's end reaches the helper: `sshd` hangs up, so the helper's stdin ends
    // and it stops its calls. SIGTERM takes that same path (Ruling B-T3a). Not SIGKILL: no real cut
    // kills the remote helper, and a killed helper leaves its dev server running for good.
    process.kill(helper, "SIGTERM");

    const states = await waitUntil(
      async () => {
        const seen = await hostStates();
        const down = seen.findIndex((text) => text.startsWith("machine down since "));
        return down >= 0 && seen.slice(down + 1).includes("connected") && seen;
      },
      { timeout: 90_000, message: `${SSH_ALIAS} unreachable, then connected again` },
    );
    expect(states[0]).toBe("connected");
    // A helper that ends is the host's reason here; a link lost under a real `ssh` (exit 255) shows its last line (the engine's tests, Task 1).
    expect(states.find((text) => text.startsWith("machine down since "))).toMatch(/^machine down since \d\d:\d\d: the helper exited$/);
    const [again] = await waitUntil(() => sshHelpers().length === 1 && sshHelpers(), { message: "a new helper behind acme-box" });
    expect(again).not.toBe(helper);
    await closeSettings();

    // Spec §4.6: the new connection is reconciled again, as a relaunch would be.
    await waitUntil(() => reconcileLines().length === reconciles + 1, { timeout: 90_000, message: "a second reconcile of acme-box" });
    // Its row is the same: kept, so no "adopted" line (an engine test adopts a newer copy, `run_workers_resume`).
    const item = store().hud.items["acme-demo-17"];
    expect(item.worker).toMatchObject({ id: workerId, state: "blocked", host: SSH_ALIAS });
    expect(history("acme-demo-17").filter((line) => line.startsWith("adopted "))).toEqual([]);
    expect(bgStarts("gh-17")).toHaveLength(1);
    expect(openQuestions("text", "acme-demo-17").map(([id]) => id)).toEqual([asked]);
    // The cut ends the old helper's dev server, as a real link's end does (its stdin's end); the new
    // helper serves its own, which ends with the app. None outlives the session.
    await waitUntil(() => !isAlive(server), { message: `the old helper's dev server ${server} ended with the cut` });
    await waitUntil(() => servedPids().length === 2 && isAlive(servedPids()[1]), { message: "the new helper's own dev server" });
  });

  it("the answer reaches gh-17 on the new helper; its QA: line asks the qa card and opens one tunnel with the verbatim argv, which the answer ends", async () => {
    const [asked] = openQuestions("text", "acme-demo-17")[0];
    await select("acme-demo-17");
    expect((await answerText(asked, "UTC")).note).toBe("sent to gh-17");

    const [id, question] = await waitForQuestion("qa", "acme-demo-17", { timeout: 90_000 });
    expect(question.round).toBe(1);
    expect(question.env.url).toBe(QA_URL);
    expect(store().hud.items["acme-demo-17"].worker.host).toBe(SSH_ALIAS);
    expect(history("acme-demo-17")).toContain(`QA: ${QA_URL} @ 5f06c59`);
    expect(history("acme-demo-17").filter((line) => line.startsWith("worker gh-17 started"))).toHaveLength(1);
    expect(bgStarts("gh-17")).toHaveLength(1);

    const [line] = await waitUntil(() => tunnelLog().length > 0 && tunnelLog(), { message: "the tunnel's argv in the stub's log" });
    expect(line).toBe(TUNNEL_ARGV);
    [tunnelPid] = await waitUntil(() => tunnels().length === 1 && tunnels(), { message: "the tunnel's process" });
    await waitUntil(() => listening(SSH_QA_PORT), { message: `the tunnel's port ${SSH_QA_PORT} bound` });
    expect(tunnelLog()).toHaveLength(1);

    const taken = await passQa(id);

    expect(taken.note).toBe("sent to gh-17");
    await waitUntil(() => !isAlive(tunnelPid), { message: "the tunnel ended by the answer" });
    await waitUntil(async () => !(await listening(SSH_QA_PORT)), { message: `port ${SSH_QA_PORT} free again` });
  });

  it("a QA address on acme-box: the next qa card's link names it, and no tunnel opens", async () => {
    // The QA pass brings gh-17's second `QUESTION:`, a yes or no (issue #62: a `choice` of Yes and No): round 2 waits
    // on its answer, so the address lands first.
    const [asked] = await waitForQuestion("choice", "acme-demo-17", { timeout: 90_000 });
    await openSettings("hosts");
    await openHost(SSH_ALIAS);
    await typeOver(`[data-host='${SSH_ALIAS}'] [data-part='qa-address']`, QA_ADDRESS);
    await browser.keys("Enter");
    await waitUntil(() => store().hosts.find((host) => host.name === SSH_ALIAS)?.settings.qaAddress === QA_ADDRESS, {
      message: "the QA address in store.json",
    });
    await closeSettings();
    await select("acme-demo-17");
    expect((await answer(asked, "Yes")).note).toBe("sent to gh-17");

    const [id, question] = await waitUntil(
      () => {
        const open = openQuestions("qa", "acme-demo-17");
        return open.length === 1 && open[0][1].round === 2 && open[0];
      },
      { timeout: 90_000, message: "the round 2 qa card" },
    );
    expect(question.env.url).toBe(QA_URL);
    const href = await waitInPage((card) => document.querySelector(`${card} a[href]`)?.getAttribute("href"), [`[data-testid='question-${id}']`], {
      message: "the round 2 card's link",
    });
    expect(href).toBe(`http://${QA_ADDRESS}:${SSH_QA_PORT}/audit`);
    // Round 1's tunnel was up within a moment of its card: as long again, and still none.
    await new Promise((resolve) => setTimeout(resolve, 2_000));
    expect(tunnelLog()).toHaveLength(1);
    expect(tunnels()).toEqual([]);
    expect(bgStarts("gh-17")).toHaveLength(1);
  });
});
