import { readFileSync } from "node:fs";
import { join } from "node:path";
import { OLD_STORE_WORKER } from "../scenarios.mjs";
import { batchOf, bgStarts, claudeLog, readStore as store, select, waitAtRest, waitInPage, waitUntil } from "../support.mjs";

/**
 * User-flow P3 Task 19, the store migration (the plan's "The store migration"): F2's schema-7 store, a live Run past
 * its gate (`run-1` answered Yes with acme-api-5 left out) whose Worker gh-17 works on acme-demo-17, opens as batch
 * `run`: the Worker is kept (the one `--bg` the scenario started as the older engine did, no new start), and the
 * answered card's left-out row stays out.
 */

/** The fake `claude`'s `agents` calls: how the engine reads its Workers (`claude agents --json`). */
function agentsCalls() {
  return claudeLog().filter(({ argv }) => argv[1] === "agents");
}

/** The row the scenario's start left in the fake's agents list: the session the store names. */
function startedRow() {
  const rows = JSON.parse(readFileSync(join(process.env.JARVIS_E2E_CLAUDE_CONFIG, "fake-agents.json"), "utf8"));
  return rows.find((row) => row.name === OLD_STORE_WORKER);
}

describe("an old store in the app: a schema-7 live Run opens as batch run, its Worker kept, its left-out row out", () => {
  let worker;

  it("opens the Run as batch run, open, at schema 11 (P6), with acme-demo-17's Worker as the store named it", async () => {
    worker = startedRow();
    await waitUntil(() => store().schema === 11 && batchOf("run")?.state === "open", { timeout: 30_000, message: "the store at schema 11 with batch run open" });

    const run = batchOf("run");
    expect(run.source).toEqual({ type: "iteration", project: "acme/7" });
    expect([...run.repos].sort()).toEqual(["acme/api", "acme/demo"]);
    expect(store().hud.items["acme-demo-17"].batch).toBe("run");
    await expect($("[data-testid='hex-acme-demo-17']")).toBeDisplayed();
  });

  it("keeps gh-17: after the engine read its Workers, the Item's Worker is the same session, working, and the fake logged one --bg", async () => {
    // A read of the fake's agents list after the open, then the next one: the first's result has landed.
    const seen = agentsCalls().length;
    await waitUntil(() => agentsCalls().length > seen + 1, { timeout: 60_000, message: "two reads of the agents list after the open" });

    const item = store().hud.items["acme-demo-17"];
    expect(item.worker).toMatchObject({ id: worker.id, sessionId: worker.sessionId, state: "working" });
    expect(bgStarts(OLD_STORE_WORKER)).toHaveLength(1);
    expect(claudeLog().filter(({ argv }) => argv.includes("--bg"))).toHaveLength(1);
  });

  it("keeps acme-api-5 left out: its answered card's row shows left out, and no Worker starts on it", async () => {
    const item = store().hud.items["acme-api-5"];
    expect(item).toMatchObject({ class: "todo", next: "left out at the gate" });
    expect(item.worker ?? null).toBeNull();
    expect(bgStarts("gh-5")).toHaveLength(0);

    // The answered card keeps its row while one of its Items is selected; its toggle opens it read-only.
    await select("acme-api-5");
    await waitAtRest("[data-testid='row-run-1']");
    await $("#toggle-run-1").click();
    await waitInPage(() => document.querySelector("[data-testid='question-run-1'] [data-item='acme-api-5']")?.getAttribute("data-left-out") === "true", [], {
      message: "run-1's acme-api-5 row left out",
    });
  });
});
