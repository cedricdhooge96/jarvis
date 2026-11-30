import { waitFor, within } from "@testing-library/react";
import planReviewerText from "../../../../engine/prompts/review-plan.md?raw";
import workerText from "../../../../engine/prompts/worker.md?raw";
import workerFrame from "../../../../engine/prompts/worker.frame.md?raw";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { flowCase } from "../../transport/fixtureViews";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { Request } from "../../protocol/generated/Request";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../../model/flowLayers";
import { cleanUp, flowsDoc, flowsDocsSent, IMPLEMENT_BUILT_IN, IMPLEMENT_SET_HERE, mineDoc, openFlows, PLAN_BUILT_IN, PLAN_REVIEWER_BUILT_IN, promptAt, SET_HERE } from "./flows-test-support";

afterEach(cleanUp);

const flowsPage = () => document.querySelector<HTMLElement>("[data-repo-page=flows]")!;
const panel = () => flowsPage().querySelector<HTMLElement>("[data-part=step-panel]")!;
const editor = () => flowsPage().querySelector<HTMLElement>("[data-part=prompt-editor]")!;
const text = () => within(editor()).getByRole("textbox", { name: "Your text" }) as HTMLTextAreaElement;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
/** The prompts read, each once (StrictMode runs the editor's read twice in development). */
const promptReads = (app: Awaited<ReturnType<typeof openFlows>>) => [
  ...new Map(
    app.transport.sent
      .flatMap((request: Request) => (request.type === "prompt.get" ? [[request.repo, request.flow, request.step, request.which, ...((request as { below?: boolean }).below === true ? [true] : [])]] : []))
      .map((read) => [read.join(" "), read]),
  ).values(),
];

/** Opens step `step`'s panel, then its full prompt. */
async function openPrompt(step: string): Promise<void> {
  await userEvent.click(flowsPage().querySelector<HTMLElement>(`[data-step-card="${step}"] [data-action=open-step]`)!);
  await waitFor(() => expect(panel().dataset["step"]).toBe(step));
  await userEvent.click(panel().querySelector<HTMLElement>("[data-action=open-prompt]")!);
  await waitFor(() => expect(editor().dataset["state"]).toBe("read"));
}

test("the_prompt_editor_loads_its_text_with_prompt_get", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await openPrompt("implement");

  // A page of the Flows tab, not a dialog: the breadcrumb names where it is, and the text came with prompt.get.
  expect(editor().closest("dialog[data-part=step-sheet]")).toBeNull();
  expect(editor().querySelector("[data-part=prompt-crumb]")?.textContent).toBe("Flows › Feature › 7 Implement, tests first › Full prompt");
  expect(promptReads(app)).toEqual([["acme/site", "feature", "implement", "main"]]);
  expect(text().value).toBe("Implement the issue my way.");
  // Set in this repository: the cyan badge, the size in words.
  expect(editor().querySelector("[data-part=this-repo]")?.textContent).toBe("This repo");
  expect(editor().querySelector("[data-part=prompt-size]")?.textContent).toBe("0.1 KiB of 64 KiB");
  // Cancel goes back to the step panel, nothing staged.
  await userEvent.click(within(editor()).getByRole("button", { name: "Cancel" }));
  expect(bar()).toBeNull();
  await waitFor(() => expect(flowsPage().querySelector("[data-part=prompt-editor]")).toBeNull());
  expect(panel().dataset["step"]).toBe("implement");
});

test("the_prompt_editor_shows_the_frame_read_only", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await openPrompt("implement");

  // D15: the engine's frame before and after the text, read only, its placeholders in it.
  const before = editor().querySelector<HTMLElement>("[data-part=frame-before]")!;
  const after = editor().querySelector<HTMLElement>("[data-part=frame-after]")!;
  expect(before.textContent).toMatch(/Engine frame · before your text · read only/);
  expect(before.textContent).toContain("{repo}");
  expect(after.textContent).toMatch(/Engine frame · after your text · read only/);
  expect(within(before).queryByRole("textbox")).toBeNull();
  expect(within(after).queryByRole("textbox")).toBeNull();
  // The text holds no placeholder: the rail lists them as the frame's only.
  expect(editor().querySelector("[data-part=placeholders]")?.textContent).toMatch(/\{repo\}/);
  // Ruling R6: Your instructions are a block of their own after the text, never a heading inside it.
  expect(editor().querySelector("[data-part=instructions-line]")?.textContent).toBe("Your instructions come after your text, in the block below; the step panel edits them.");
  expect(editor().querySelector("[data-part=instructions-block]")?.textContent).not.toContain("##");
  expect(editor().querySelector("[data-part=text-caption]")?.textContent).toBe("Your text · editable");
});

test("SAVE stages the text into the draft; Apply sends it, with no read-back over it", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await openPrompt("implement");

  await userEvent.clear(text());
  await userEvent.type(text(), "Implement it in small commits.");
  expect(flowsDocsSent(app)).toHaveLength(0);
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(flowsPage().querySelector("[data-part=prompt-editor]")).toBeNull());
  expect(bar()?.textContent).toMatch(/1 change not applied/);

  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.prompt).toBe("Implement it in small commits.");
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.instructions).toBe("Use the rules in docs/clean-code.md.");
  expect(promptReads(app)).toEqual([["acme/site", "feature", "implement", "main"]]);
  await waitFor(() => expect(bar()?.textContent).toMatch(/1 change applied/));
});

test("reset_prompt_goes_back_one_layer", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_BUILT_IN }, { below: true });
  app.transport.showOnTake(flowCase("PromptEditor: reset_prompt_goes_back_one_layer"));
  await openPrompt("implement");

  // My defaults sets no prompt here, so Reset goes back to the default; it is an unsaved change until SAVE.
  expect(within(editor()).queryByRole("button", { name: "Reset to my default" })).toBeNull();
  await userEvent.click(within(editor()).getByRole("button", { name: "Reset to default" }));
  await waitFor(() => expect(editor().querySelector("[data-part=reset-note]")?.textContent).toBe("This is the default text. SAVE puts it back."));
  // The text below this layer, read with prompt.get's `below`: the built-in text.
  expect(text().value).toBe(workerText);
  expect(flowsDocsSent(app)).toHaveLength(0);
  expect(bar()).toBeNull();
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));

  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  // The layer's prompt is null (Reset: the layer below holds), never the lower text copied in.
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.prompt).toBeNull();
  await waitFor(() => expect(bar()?.textContent).toMatch(/1 change applied/));
});

test("a staged Reset stays when the editor opens again (I1)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_BUILT_IN }, { below: true });
  await openPrompt("implement");
  await userEvent.click(within(editor()).getByRole("button", { name: "Reset to default" }));
  await waitFor(() => expect(editor().querySelector("[data-part=reset-note]")).toBeTruthy());
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  expect(panel().querySelector("[data-part=full-prompt]")?.textContent).toMatch(/STAGED · back one layer/);

  // Opened again: the Reset is still what the editor holds, and SAVE keeps it.
  await userEvent.click(panel().querySelector<HTMLElement>("[data-action=open-prompt]")!);
  await waitFor(() => expect(editor().dataset["state"]).toBe("read"));
  expect(editor().querySelector("[data-part=reset-note]")?.textContent).toBe("Staged: the layer below holds.");
  expect(text().value).toBe("");
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.prompt).toBeNull();
});

test("Reset names My defaults when My defaults sets the prompt, and shows its text (I2)", async () => {
  const mine = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), prompt: "Implement it the team's way." } } } } };
  const app = await openFlows({ inbox: [mineDoc({ flows: mine }), flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  app.transport.setReply("prompt.get", { ok: true, result: promptAt("Implement it the team's way.", "myDefault") }, { below: true });
  await openPrompt("implement");

  await userEvent.click(within(editor()).getByRole("button", { name: "Reset to my default" }));
  await waitFor(() => expect(text().value).toBe("Implement it the team's way."));
  expect(editor().querySelector("[data-part=reset-note]")?.textContent).toBe("This is My defaults' text. SAVE puts it back.");
  expect(promptReads(app).at(-1)).toEqual(["acme/site", "feature", "implement", "main", true]);
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  // Reset is none at this layer: My defaults' text holds, never copied up.
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.prompt).toBeNull();
});

test("SAVE on step 5 stages each tab the user changed (M2)", async () => {
  const app = await openFlows();
  app.transport.setReply("prompt.get", { ok: true, result: PLAN_BUILT_IN }, { step: "plan", which: "main" });
  app.transport.setReply("prompt.get", { ok: true, result: PLAN_REVIEWER_BUILT_IN }, { step: "plan", which: "planReviewer" });
  await openPrompt("plan");
  // The editor starts from the built-in text (no layer sets one): replace it.
  await userEvent.clear(text());
  await userEvent.type(text(), "Plan in small steps.");
  await userEvent.click(within(editor()).getByRole("tab", { name: "Plan reviewer" }));
  await waitFor(() => expect(editor().dataset["which"]).toBe("planReviewer"));
  await waitFor(() => expect(editor().dataset["state"]).toBe("read"));
  await userEvent.clear(text());
  await userEvent.type(text(), "Doubt a plan with no test.");
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const plan = flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.plan;
  // Ruling R29: the plan reviewer's prompt is its own step key, beside `prompt`; the options are not touched.
  expect([plan?.prompt, plan?.reviewerPrompt, plan?.options]).toEqual(["Plan in small steps.", "Doubt a plan with no test.", null]);
});

test("Your instructions show read only after the text, edited in the step panel (Ruling R6)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await openPrompt("implement");
  const block = editor().querySelector<HTMLElement>("[data-part=instructions-block]")!;
  expect(block.textContent).toMatch(/Use the rules in docs\/clean-code\.md\./);
  expect(within(block).queryByRole("textbox")).toBeNull();
  await userEvent.click(within(editor()).getByRole("button", { name: "Edit in the step panel" }));
  await waitFor(() => expect(flowsPage().querySelector("[data-part=prompt-editor]")).toBeNull());
  expect(panel().dataset["step"]).toBe("implement");
});

test("Undo puts back the text the editor held at SAVE (M7)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await openPrompt("implement");
  await userEvent.clear(text());
  await userEvent.type(text(), "A new way.");
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/1 change applied/));
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=undo-settings]")!);
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(2));
  expect(flowsDocsSent(app)[1]!.layer.flows["feature"]?.steps.implement?.prompt).toBe("Implement the issue my way.");
});

test("a migrated prompt over 64 KiB holds every Apply until the editor shortens it", async () => {
  const long = "x".repeat(65 * 1024 + 100);
  // The snapshot carries no prompt text (cut 8): the HUD learns the size from the read-back below, the text the engine holds.
  const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), prompt: "A migrated prompt." } } } } };
  const app = await openFlows({ inbox: [flowsDoc(layer)] });
  // The engine reads the prompt set here back (`prompt::view`).
  app.transport.setReply("prompt.get", { ok: true, result: { editable: long, frame: workerFrame, source: "setHere" } });

  // An unrelated change: the read-back finds the prompt too large, names it and sends nothing.
  await userEvent.click(within(flowsPage().querySelector<HTMLElement>('[data-step-card="claim"]')!).getByRole("switch"));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/Feature step 7 Implement, tests first is 65.1 KiB of 64 KiB: shorten it in its editor to apply/));
  expect(flowsDocsSent(app)).toHaveLength(0);

  await openPrompt("implement");
  const size = () => editor().querySelector<HTMLElement>("[data-part=prompt-size]")!;
  expect(size().textContent).toBe("Too large: 65.1 KiB of 64 KiB");
  expect(size().dataset["tone"]).toBe("danger");
  const save = within(editor()).getByRole("button", { name: "Save" });
  expect(save.hasAttribute("disabled") || save.getAttribute("aria-disabled") === "true").toBe(true);

  await userEvent.clear(text());
  await userEvent.type(text(), "Short.");
  expect(size().textContent).toBe("0.1 KiB of 64 KiB");
  expect(size().dataset["tone"]).toBe("muted");
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const sent = flowsDocsSent(app)[0]!.layer.flows["feature"];
  expect([sent?.steps.implement?.prompt, sent?.steps.claim?.on]).toEqual(["Short.", false]);
});

test("step 5 has a tab per prompt: the planner's and the plan reviewer's, each its own text", async () => {
  const app = await openFlows();
  app.transport.setReply("prompt.get", { ok: true, result: PLAN_BUILT_IN }, { step: "plan", which: "main" });
  app.transport.setReply("prompt.get", { ok: true, result: PLAN_REVIEWER_BUILT_IN }, { step: "plan", which: "planReviewer" });
  await openPrompt("plan");

  const tabs = within(editor()).getByRole("tablist", { name: "Step 5's prompts" });
  expect(within(tabs).getAllByRole("tab").map((tab) => tab.textContent)).toEqual(["Planner", "Plan reviewer"]);
  await userEvent.click(within(tabs).getByRole("tab", { name: "Plan reviewer" }));
  await waitFor(() => expect(promptReads(app).at(-1)).toEqual(["acme/site", "feature", "plan", "planReviewer"]));
  await waitFor(() => expect(editor().dataset["state"]).toBe("read"));
  // The built-in plan reviewer's text, from the default (Task 10's `prompt.get`): replace it.
  expect(text().value).toBe(planReviewerText);
  await userEvent.clear(text());
  await userEvent.type(text(), "Doubt any plan with no test.");
  await userEvent.click(within(editor()).getByRole("button", { name: "Save" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.plan).toMatchObject({ reviewerPrompt: "Doubt any plan with no test.", options: null });
});

test("a remote tab reads the full prompt: no Save, no Reset, the text in a read-only block (D17)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)], role: "remote" });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await openPrompt("implement");

  expect(editor().querySelector("[data-part=prompt-lock]")?.textContent).toBe("Read only here. Edit the full prompt at the desktop.");
  expect(editor().querySelector("[data-part=text-caption]")?.textContent).toBe("Your text · read only here");
  expect(within(editor()).queryByRole("textbox")).toBeNull();
  expect(editor().querySelector("[data-part=prompt-text]")?.textContent).toBe("Implement the issue my way.");
  for (const name of ["Save", "Cancel", /^Reset/]) {
    expect(within(editor()).queryByRole("button", { name })).toBeNull();
  }
});
