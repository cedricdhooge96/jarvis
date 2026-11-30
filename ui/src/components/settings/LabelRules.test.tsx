import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import { emptyFlowPatch, emptyLayer } from "../../model/flowLayers";
import { cleanUp, flowsDoc, flowsDocsSent, IMPLEMENT_SET_HERE, openFlows, SET_HERE } from "./flows-test-support";

afterEach(cleanUp);

const flowsPage = () => document.querySelector<HTMLElement>("[data-repo-page=flows]")!;
const rules = () => flowsPage().querySelector<HTMLElement>("[data-part=label-rules]")!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

test("a_label_rule_picks_a_flow", async () => {
  const app = await openFlows();

  // Board 3.6's line: no rule yet, so Jarvis proposes a flow.
  expect(rules().querySelector("[data-part=label-rules-line]")?.textContent).toBe("Which flow for an Item? No label rule. Jarvis proposes one and shows it on the start card.");
  await userEvent.click(within(rules()).getByRole("button", { name: "Change" }));
  await userEvent.click(within(rules()).getByRole("button", { name: "+ Add rule" }));
  await userEvent.type(within(rules()).getByRole("textbox", { name: "Label of rule 1" }), "bug");
  await userEvent.selectOptions(within(rules()).getByRole("combobox", { name: "Flow of rule 1" }), "quick-fix");

  // The line reads the staged rule, and Apply sends it in the flows doc.
  expect(rules().querySelector("[data-part=label-rules-line]")?.textContent).toBe("Which flow for an Item? Label 'bug' → Quick fix. Else Jarvis proposes one and shows it on the start card.");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.labelRules).toEqual([{ label: "bug", flow: "quick-fix" }]);
  await waitFor(() => expect(bar()?.textContent).toMatch(/applied/));
  expect(rules().querySelector("[data-part=label-rules-line]")?.textContent).toMatch(/Label 'bug' → Quick fix\./);
});

test("a label rule with no label waits for Apply with its reason, and Remove takes a rule out", async () => {
  const layer: FlowLayer = { ...emptyLayer(), labelRules: [{ label: "spike", flow: "research" }] };
  const app = await openFlows({ inbox: [flowsDoc(layer)] });

  await userEvent.click(within(rules()).getByRole("button", { name: "Change" }));
  await userEvent.click(within(rules()).getByRole("button", { name: "+ Add rule" }));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/name the label of rule 2/));
  expect(flowsDocsSent(app)).toHaveLength(0);
  await userEvent.click(within(rules()).getByRole("button", { name: "Remove rule 2" }));
  await userEvent.click(within(rules()).getByRole("button", { name: "Remove rule 1" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.labelRules).toEqual([]);
});

test("a rule may name a user flow of the repository", async () => {
  const layer: FlowLayer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };
  await openFlows({ inbox: [flowsDoc(layer)] });

  await userEvent.click(within(rules()).getByRole("button", { name: "Change" }));
  await userEvent.click(within(rules()).getByRole("button", { name: "+ Add rule" }));
  const pick = within(rules()).getByRole("combobox", { name: "Flow of rule 1" }) as HTMLSelectElement;
  expect([...pick.options].map((option) => option.textContent)).toEqual(["Feature", "Quick fix", "Quick task", "Research", "Brainstorm", "Docs only"]);
});

test("a remote tab changes the label rules too: they are choices, not what runs (D17)", async () => {
  const app = await openFlows({ role: "remote" });

  await userEvent.click(within(rules()).getByRole("button", { name: "Change" }));
  await userEvent.click(within(rules()).getByRole("button", { name: "+ Add rule" }));
  await userEvent.type(within(rules()).getByRole("textbox", { name: "Label of rule 1" }), "spike");
  await userEvent.selectOptions(within(rules()).getByRole("combobox", { name: "Flow of rule 1" }), "research");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.labelRules).toEqual([{ label: "spike", flow: "research" }]);
  await waitFor(() => expect(bar()?.textContent).toMatch(/applied/));
});

test("a label-rule change carries a full prompt set here back (Ruling R4)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await userEvent.click(within(rules()).getByRole("button", { name: "Change" }));
  await userEvent.click(within(rules()).getByRole("button", { name: "+ Add rule" }));
  await userEvent.type(within(rules()).getByRole("textbox", { name: "Label of rule 1" }), "bug");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.prompt).toBe("Implement the issue my way.");
});
