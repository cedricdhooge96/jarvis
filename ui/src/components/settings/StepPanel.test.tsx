import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { flowCase } from "../../transport/fixtureViews";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../../model/flowLayers";
import { FIELD_HELP, OPTION_HELP, STEP_HELP } from "../../model/settings/flows";
import { cleanUp, flowsDoc, flowsDocsSent, openFlows, planReviewerFrame, promptAt, SET_HERE } from "./flows-test-support";

afterEach(cleanUp);

const flowsPage = () => document.querySelector<HTMLElement>("[data-repo-page=flows]")!;
const panel = () => flowsPage().querySelector<HTMLElement>("[data-part=step-panel]")!;
const row = (name: string) => within(panel()).getByRole("group", { name });
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

/** Opens step `step`'s panel by its card's name. */
async function select(step: string): Promise<void> {
  await userEvent.click(flowsPage().querySelector<HTMLElement>(`[data-step-card="${step}"] [data-action=open-step]`)!);
  await waitFor(() => expect(panel().dataset["step"]).toBe(step));
}

/** A taken `myDefaults` doc with `fields`. */
const mineDoc = (fields: Record<string, unknown>, at = "2026-11-18T09:20:00.000Z"): InboxEntry => ({ id: `${Date.parse(at)}-myDefaults-a`, kind: "myDefaults", at, doneAt: at, note: null, ...fields }) as InboxEntry;

test("the panel holds the generic six and the step's own options", async () => {
  await openFlows();
  await select("review");

  expect(within(panel()).getByRole("heading", { name: /Step 9 Review/ })).toBeTruthy();
  for (const name of ["On", "Who decides", "Model", "Your instructions", "Run when", "If it fails"]) {
    expect(row(name), name).toBeTruthy();
  }
  expect(within(row("Who decides")).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["✓ Automatic", "Ask me"]);
  expect(within(row("If it fails")).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["✓ Stop", "Retry", "Ask me", "Skip"]);
  // Step 9's options: the review group (reviewers, Blocks on, Fix rounds) and the focus.
  expect(panel().querySelector("[data-part=review-group]")).toBeTruthy();
});

test("the_builder_shows_the_fixed_values_read_only (Rulings R7, R8)", async () => {
  await openFlows();
  await select("issue");

  // Step 1 is fixed Automatic; its If it fails is fixed Stop: each row reads its value and why, with no control.
  for (const [name, value] of [["Who decides", "Automatic"], ["If it fails", "Stop"]] as const) {
    expect(within(row(name)).queryAllByRole("radio"), name).toEqual([]);
    expect(row(name).textContent, name).toContain(value);
    expect(row(name).textContent, name).toContain("Fixed for this step");
  }
  await select("design");
  expect(row("Who decides").textContent).toContain("Ask me");
  expect(within(row("Who decides")).queryAllByRole("radio")).toEqual([]);
  // Step 8 takes both: its controls stay.
  await select("checks");
  expect(within(row("If it fails")).getAllByRole("radio").length).toBe(4);
});

test("switching_off_a_needed_step_says_why", async () => {
  await openFlows();
  await select("merge");

  await userEvent.click(within(row("On")).getByRole("switch"));
  expect(panel().querySelector("[data-part=needed-by]")?.textContent).toBe("After the merge needs Merge.");
  // The Apply waits, with the reason.
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/After the merge needs Merge/));
});

test("step_2_says_same_in_every_flow", async () => {
  await openFlows();
  await select("rate");

  expect(panel().querySelector("[data-part=step-line]")?.textContent).toBe("Same in every flow.");
  // Required: no switch; the rater's model and access are its options.
  expect(within(panel()).queryByRole("group", { name: "On" })).toBeNull();
  expect(row("Rating")).toBeTruthy();
});

test("step 3 is the start card's, step 6 shows the Setup's install and files with a link to Setup", async () => {
  await openFlows();
  await select("start");
  expect(panel().querySelector("[data-part=step-line]")?.textContent).toBe("You · each batch's start card; loose work by the Add work switch.");
  expect(within(panel()).queryAllByRole("group")).toHaveLength(0);

  await select("workspace");
  expect(panel().querySelector("[data-part=workspace-facts]")?.textContent).toMatch(/Install/);
  await userEvent.click(within(panel()).getByRole("button", { name: "Open Setup" }));
  await waitFor(() => expect(document.querySelector<HTMLElement>("[data-repo-page=setup]")?.hidden).toBe(false));
});

test("reset_goes_up_one_layer", async () => {
  const mine: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { merge: { ...emptyPatch(), options: { kind: "merge", method: "rebase", missingApprovals: "ask" } } } } } };
  const here: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { merge: { ...emptyPatch(), options: { kind: "merge", method: "merge", missingApprovals: "ask" } } } } } };
  const app = await openFlows({ inbox: [mineDoc({ flows: mine }), flowsDoc(here)] });
  app.transport.showOnTake(flowCase("StepPanel: reset_goes_up_one_layer (2)"));
  await select("merge");

  const merge = row("Merge");
  expect(merge.querySelector("[data-part=source]")?.textContent).toBe("Set here");
  await userEvent.click(within(merge).getByRole("button", { name: /Reset/ }));
  // Staged: the value of the layer below shows, My defaults' rebase, and its words name that layer.
  expect(within(merge).getByRole("radio", { name: "Rebase" }).getAttribute("aria-checked")).toBe("true");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.merge?.options).toBeNull();
  await waitFor(() => expect(row("Merge").querySelector("[data-part=source]")?.textContent).toBe("My default"));
});

test("a_remote_tab_reads_what_runs_read_only", async () => {
  await openFlows({ inbox: [flowsDoc(SET_HERE)], role: "remote" });
  await select("implement");

  // Your instructions: words, read only (D17); the switches and choices stay editable.
  expect(within(row("Your instructions")).queryByRole("textbox")).toBeNull();
  expect(row("Your instructions").querySelector("[data-part=read-only-value]")?.textContent).toBe("Use the rules in docs/clean-code.md.");
  expect(within(row("If it fails")).getByRole("radio", { name: "Retry" }).hasAttribute("disabled")).toBe(false);

  await select("review");
  // Step 9's review settings stay desktop-only (Ruling R2): no Remove, no + Add reviewer.
  expect(within(panel()).queryByRole("button", { name: "+ Add reviewer" })).toBeNull();
  expect(within(panel()).queryByRole("button", { name: /Remove reviewer/ })).toBeNull();
  // A new flow changes what runs (D17): no + New flow on a remote tab.
  expect(within(flowsPage()).queryByRole("button", { name: "+ New flow" })).toBeNull();
});

test("a migrated text over 4 KiB stays visible and editable, and Apply says why it waits", async () => {
  const long = "x".repeat(5000);
  const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), instructions: long } } } } };
  const app = await openFlows({ inbox: [flowsDoc(layer)] });
  await select("implement");

  const field = within(row("Your instructions")).getByRole("textbox") as HTMLTextAreaElement;
  expect(field.value).toBe(long);
  expect(row("Your instructions").querySelector("[data-part=size]")?.textContent).toBe("Too large: 4.9 KiB of 4 KiB");
  // Another change to the same repository waits until the text is shortened.
  await select("claim");
  await userEvent.click(within(row("On")).getByRole("switch"));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/Implement, tests first: Your instructions are 4.9 KiB of 4 KiB: shorten them to apply/));
  expect(flowsDocsSent(app)).toHaveLength(0);
  // Shortened, it goes.
  await select("implement");
  await userEvent.clear(within(row("Your instructions")).getByRole("textbox"));
  await userEvent.type(within(row("Your instructions")).getByRole("textbox"), "Short.");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.instructions).toBe("Short.");
});

// Step 9's review settings (Ruling R2; the Setup's Review row moved here in user-flow P4).
const group = () => panel().querySelector<HTMLElement>("[data-part=review-group]")!;
const lines = () => [...group().querySelectorAll<HTMLElement>("[data-reviewer]")].map((each) => [each.querySelector("[data-part=entry-text]")?.textContent, each.querySelector("[data-part=source]")?.textContent]);

test("step 9 lists its reviewers with their sources, and the default has no Reset", async () => {
  await openFlows();
  await select("review");
  expect(lines()).toEqual([["Claude · the highest model · fresh session", "Default"]]);
  expect(group().querySelector("[data-pr-bot=off]")).toBeTruthy();
  expect(within(row("Review")).queryByRole("button", { name: /Reset/ })).toBeNull();
});

test("step 9: turning on the PR bot stages it, and Apply sends the review in the flows doc", async () => {
  const app = await openFlows();
  await select("review");

  await userEvent.click(within(group().querySelector<HTMLElement>("[data-pr-bot=off]")!).getByRole("button", { name: "Turn on the PR bot Copilot" }));
  // One chip on the row (Ruling R44): the PR bot's state, ON.
  expect(lines().at(-1)).toEqual(["PR bot · Copilot (acts on the PR, step 12)", undefined]);
  expect(group().querySelector("[data-reviewer='2'] [data-pr-bot-state=on]")?.textContent).toBe("ON");
  await userEvent.click(within(group()).getByRole("button", { name: "Critical" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.review?.options).toEqual({
    kind: "review",
    focus: null,
    reviewers: [{ kind: "claude", class: null, effort: null }, { kind: "prBot", bot: "copilot" }],
    blocksOn: ["important"],
    fixRounds: 2,
  });
});

test("step 9: each reviewer is one framed row of one shape: number, name on one line, one chip and one action at the right (Ruling R44)", async () => {
  await openFlows();
  await select("review");
  await userEvent.click(within(group().querySelector<HTMLElement>("[data-pr-bot=off]")!).getByRole("button", { name: "Turn on the PR bot Copilot" }));
  const rows = [...group().querySelectorAll<HTMLElement>("[data-reviewer]")];
  expect(rows).toHaveLength(2);
  for (const row of rows) {
    const name = row.querySelector<HTMLElement>("[data-part=entry-text]")!;
    expect(row.querySelector("[data-part=entry-number]")?.textContent).toBe(row.dataset["reviewer"]);
    // The name is never cut (a phone has no tooltip): it wraps.
    expect(name.scrollWidth).toBeLessThanOrEqual(name.clientWidth + 1);
    // One chip and one action, at the right of the name's line.
    expect(row.querySelectorAll("[data-part=entry-end] > *")).toHaveLength(2);
    const top = (element: Element) => Math.round(element.getBoundingClientRect().top + element.getBoundingClientRect().height / 2);
    const end = row.querySelector<HTMLElement>("[data-part=entry-end]")!;
    expect(Math.abs(top(end) - top(name))).toBeLessThanOrEqual(12);
    expect(getComputedStyle(row).borderTopStyle).toBe("solid");
  }
});

test("step 9's fix rounds step within their bounds", async () => {
  await openFlows();
  await select("review");
  const rounds = () => (within(group()).getByRole("spinbutton", { name: "Fix rounds" }) as HTMLInputElement).value;
  expect(rounds()).toBe("2");
  await userEvent.click(within(group()).getByRole("button", { name: "More fix rounds" }));
  expect(rounds()).toBe("3");
});

test("a value the engine refuses: the Apply bar says it refused 1 of 1 with its reason, and Discard clears the bar", async () => {
  const app = await openFlows();
  await select("afterMerge");

  // The HUD lets an unclosed group through (the pattern's dialect is the engine's); the engine refuses the doc.
  const cherry = row("Cherry-pick");
  await userEvent.type(within(cherry).getByRole("textbox", { name: "Cherry-pick by the field" }), "Release");
  await userEvent.type(within(cherry).getByRole("textbox", { name: "Its pattern" }), "^v(\\d+");
  await userEvent.type(within(cherry).getByRole("textbox", { name: "Onto the branch" }), "release/$1");
  // The engine's refusal (`flow::refusal`'s cherry-pick pattern, which its tests pin), in its words.
  app.transport.refuseNext("inbox.add", "invalid", "feature: cherryPick pattern is not a valid pattern: unclosed group");
  await apply();

  await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("The engine refused 1 of 1"));
  expect(bar()?.textContent).toMatch(/cherryPick pattern is not a valid pattern/);
  expect(flowsDocsSent(app)).toHaveLength(1);
  // The value stays staged; Discard drops it and the bar goes.
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=discard-settings]")!);
  await waitFor(() => expect(bar()).toBeNull());
  expect((within(row("Cherry-pick")).getByRole("textbox", { name: "Its pattern" }) as HTMLInputElement).value).toBe("");
});

/** Feature's step 5 with a plan reviewer's prompt at SET HERE (its own step key, Ruling R29), its word limit 80. */
const REVIEWER_HERE: FlowLayer = {
  ...emptyLayer(),
  flows: {
    feature: {
      ...emptyFlowPatch(),
      steps: { plan: { ...emptyPatch(), reviewerPrompt: "Review the plan my way.", options: { kind: "plan", fields: ["outcome", "approach", "changes", "notDoing", "doneWhen", "youDecide"], wordLimit: 80 } } },
    },
  },
};

const planSent = (app: Awaited<ReturnType<typeof openFlows>>) => flowsDocsSent(app).at(-1)?.layer.flows["feature"]?.steps.plan;
const planOptionsSent = (app: Awaited<ReturnType<typeof openFlows>>) => planSent(app)?.options;

test("Rulings R4, R29: a Reset of the Plan card drops only the options; the plan reviewer's prompt keeps its own key", async () => {
  const app = await openFlows({ inbox: [flowsDoc(REVIEWER_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: promptAt("Review the plan my way.", "setHere", planReviewerFrame) });
  app.transport.showOnTake(flowCase("StepPanel: Rulings R4, R29: a Reset of the Plan card drops only the options; the plan reviewer's prompt keeps its own key (2)"));
  await select("plan");

  await userEvent.click(within(row("Plan card")).getByRole("button", { name: /Reset/ }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(planOptionsSent(app)).toBeNull();
  // The prompt set here is read back into its own key (the snapshot has no text).
  expect(planSent(app)?.reviewerPrompt).toBe("Review the plan my way.");
  expect(app.transport.sent.filter((request) => request.type === "prompt.get").map((request) => request.type === "prompt.get" && request.which)).toEqual(["planReviewer"]);
  // It settles: the bar says applied, not "not taken".
  await waitFor(() => expect(bar()?.textContent).toMatch(/1 change applied/));
});

test("Ruling R29: a change of the Plan card leaves a plan reviewer's prompt My defaults sets where it is", async () => {
  const mine = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { plan: { ...emptyPatch(), reviewerPrompt: "My default reviewer.", options: { kind: "plan" as const, fields: ["outcome" as const], wordLimit: 60 } } } } } };
  const app = await openFlows({ inbox: [mineDoc({ flows: mine })] });
  await select("plan");

  await userEvent.click(within(row("Plan card")).getByRole("button", { name: "More words" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(planOptionsSent(app)).toEqual({ kind: "plan", fields: ["outcome"], wordLimit: 61 });
  // My defaults' prompt holds by the layers: nothing is copied up, and nothing is read back.
  expect(planSent(app)?.reviewerPrompt).toBeUndefined();
  expect(app.transport.sent.filter((request) => request.type === "prompt.get")).toEqual([]);
});

test("Ruling R4: a plan reviewer's prompt that cannot be read back holds the Reset's Apply, its step named", async () => {
  const app = await openFlows({ inbox: [flowsDoc(REVIEWER_HERE)] });
  app.transport.refuseNext("prompt.get", "not_found");
  await select("plan");
  await userEvent.click(within(row("Plan card")).getByRole("button", { name: /Reset/ }));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/Feature step 5's plan reviewer could not be read back/));
  expect(flowsDocsSent(app)).toHaveLength(0);
});

test("a user flow has no Reset: each value is its own (D24)", async () => {
  const layer: FlowLayer = {
    ...emptyLayer(),
    flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code", steps: { plan: { ...emptyPatch(), options: { kind: "plan", fields: ["doneWhen"], wordLimit: 57 } } } } },
  };
  await openFlows({ inbox: [flowsDoc(layer)] });
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="f1"]')!);
  await select("plan");
  expect(within(row("Plan card")).queryByRole("button", { name: /Reset/ })).toBeNull();
  // "Changed here" counts a built-in flow's values only.
  expect(flowsPage().querySelector("[data-part=changed-here]")).toBeNull();
});

test("step_11_offers_the_linked_pr_choice_resume_or_new_with_reset (Ruling R21)", async () => {
  const here: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { publish: { ...emptyPatch(), options: { kind: "openPr", linkedPr: "new" } } } } } };
  const app = await openFlows({ inbox: [flowsDoc(here)] });
  await select("publish");

  const linked = row("Linked PR");
  expect(within(linked).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["Resume it", "✓ Open a new PR"]);
  expect(within(linked).getByRole("radio", { name: "Open a new PR" }).getAttribute("aria-checked")).toBe("true");
  expect(linked.querySelector("[data-part=source]")?.textContent).toBe("Set here");
  // Reset puts back the built-in Feature's resume.
  await userEvent.click(within(linked).getByRole("button", { name: /Reset/ }));
  expect(within(linked).getByRole("radio", { name: "Resume it" }).getAttribute("aria-checked")).toBe("true");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.publish?.options).toBeNull();
});

test("step 11 stages a new PR on the linked PR choice (Ruling R21)", async () => {
  const app = await openFlows();
  await select("publish");

  await userEvent.click(within(row("Linked PR")).getByRole("radio", { name: "Open a new PR" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.publish?.options).toEqual({ kind: "openPr", linkedPr: "new" });
});

test("step 5's tick list says the fields show in the order they are ticked (Ruling R52)", async () => {
  await openFlows();
  await select("plan");
  expect(panel().querySelector("[data-part=plan-order]")?.textContent).toBe("The fields show in the order you tick them.");
});

test("a reviewer's name is in the text face; only a command is mono (Ruling R50)", async () => {
  await openFlows();
  await select("review");
  const name = group().querySelector<HTMLElement>("[data-reviewer='1'] [data-part=entry-text]")!;
  const mono = getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim().split(",")[0]!;
  expect(getComputedStyle(name).fontFamily.split(",")[0]).not.toBe(mono);
});

// Issue #6: a step says what it does beside its heading, and each of its values on its row: Run when, If it fails, Who
// decides and its own options.
test("a step and each of its values open their help", async () => {
  await openFlows();
  await select("review");

  await userEvent.click(within(panel()).getByRole("button", { name: "Help: step 9 Review" }));
  const stepHelp = [...panel().querySelectorAll<HTMLElement>("[data-part=help]")].find((each) => each.textContent === STEP_HELP.review);
  expect(stepHelp?.checkVisibility()).toBe(true);
  for (const [name, help] of [
    ["Who decides", FIELD_HELP.decides],
    ["Run when", FIELD_HELP.runWhen],
    ["If it fails", FIELD_HELP.ifFails],
  ] as const) {
    await userEvent.click(within(row(name)).getByRole("button", { name: `Help: ${name}` }));
    expect(row(name).querySelector<HTMLElement>("[data-part=help]")?.textContent, name).toBe(help);
  }
  await select("publish");
  await userEvent.click(within(row("Linked PR")).getByRole("button", { name: "Help: Linked PR" }));
  expect(row("Linked PR").querySelector<HTMLElement>("[data-part=help]")?.textContent).toBe(OPTION_HELP.openPr);
});
