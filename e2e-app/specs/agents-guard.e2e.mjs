import { answer, bgStarts, cardItems, changeFlow, gateQuestions, pressStart, liveBatch, claudeLog, engineLogLines, fakeRecorded, history, readStore as store, select, iterationOf, newBatch, waitForGate, waitForItem, waitInPage, waitUntil } from "../support.mjs";

// Plan 2C Task 12's write-guard variant (§8, 2C-U5): `agents.e2e.mjs`'s board, Setup and fake
// `claude` set, with `--write-guard` (`scenarios.mjs`, `agents-guard`). The reads run (the
// proposal's `IssueIds`); every mutation is held: acme-demo-6's proposal Yes writes the "would …"
// lines and blocks the Item, the fake applies nothing. Since Plan 3B (U18, replacing D23's stop)
// the gate's Yes goes on: each start the dispatch would make, the research session's too, is one
// "would start <name>" line, and no Agent nor Worker starts.

/** The engine's log line for each mutation the guard held (`github::client`). */
const HELD = "write guard: the mutation was not sent";

/** The actor's refusal of a Worker's work under the guard: a rule bug, never logged here. */
const REFUSED = "a rule handed a Worker's work under the write guard";

/** The open On Hold proposal of Item `item`, as `[id, question]`. */
function openProposal(item) {
  const taken = new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
  return Object.entries(store().hud.questions ?? {}).find(
    ([id, question]) => question.item === item && question.evidence?.startsWith("On Hold proposal") && !taken.has(id),
  );
}

describe("the Agents under the write guard: the On Hold proposal's Yes writes would lines and sends no mutation (Done-when 7, 2C-U5)", () => {
  it("asks acme-demo-6's proposal before the gate, its reads run under the guard", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });
    await waitForGate();
    // User-flow P4 (D5): the hand-off is the Research flow's, which the user picks before the start.
    await changeFlow("acme-api-8", "research");

    const [id, proposal] = openProposal("acme-demo-6");
    expect(proposal.question).toBe("Show the new payment methods: put #6 On Hold until #5?");
    await select("acme-demo-6");
    await waitInPage(
      (question, wanted) => [...(document.querySelector(`[data-testid='question-${question}']`)?.querySelectorAll("p") ?? [])].some((p) => p.textContent === wanted),
      [id, proposal.draft],
      { message: `the card of ${id} showing its draft` },
    );
    const { operations } = await fakeRecorded();
    expect(operations).toContain("IssueIds");
    expect(engineLogLines().some((line) => line.includes("github dev seams"))).toBe(true);
  });

  it("Yes blocks the Item On Hold until #5 with the would lines; the fake applies nothing and the log holds the three mutations", async () => {
    const [id] = openProposal("acme-demo-6");

    await answer(id, "Yes");

    const held = await waitForItem("acme-demo-6", (item) => item.next === "On Hold until #5", { message: "acme-demo-6 On Hold until #5" });
    expect(held.class).toBe("blocked");
    const lines = history("acme-demo-6");
    expect(lines).toContain("would link #5");
    expect(lines.some((line) => line.startsWith("would move to On Hold"))).toBe(true);
    expect(lines).toContain("would comment on #6");
    expect(lines.some((line) => /^(linked|moved to|commented on) /.test(line))).toBe(false);
    expect((await fakeRecorded()).mutations).toEqual([]);
    const logged = await waitUntil(() => {
      const found = engineLogLines().filter((line) => line.includes(HELD));
      return found.length >= 3 && found;
    }, { message: "the three held mutations in the engine's log" });
    expect(["LinkBlocker", "MoveStatus", "AddComment"].map((operation) => logged.filter((line) => line.includes(operation)).length)).toEqual([1, 1, 1]);
  });

  it("the gate's Yes goes on: the Agents' would start lines show, no Agent nor Worker starts", async () => {
    // The proposal's Yes blocks #6, so the Settled after it asks a start card without its row.
    await waitUntil(
      () => !gateQuestions().some(([, question]) => cardItems(question).includes("acme-demo-6")),
      { message: "the start card without #6" },
    );
    const gate = await waitForGate();

    const taken = await pressStart(gate, "start");

    expect(taken.note).toBe(null);
    const held = await waitForItem("acme-api-8", (item) => item.next === "would start gh-8-cause", { message: "acme-api-8 would start gh-8-cause" });
    expect(held.worker ?? null).toBe(null);
    expect(history("acme-api-8").filter((line) => line === "would start gh-8-cause")).toHaveLength(1);
    expect(liveBatch().state).toBe("open");
    expect(claudeLog().filter(({ argv }) => argv.includes("--bg"))).toEqual([]);
    expect(bgStarts("gh-8-cause")).toHaveLength(0);
    expect((await fakeRecorded()).mutations).toEqual([]);
    expect(engineLogLines().filter((line) => line.includes(REFUSED))).toEqual([]);
  });
});
