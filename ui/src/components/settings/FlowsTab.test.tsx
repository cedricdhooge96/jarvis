import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { flowCase } from "../../transport/fixtureViews";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../../model/flowLayers";
import { atWindow, PHONE_WINDOW } from "../test-support";
import { cleanUp, flowsDoc, flowsDocsSent, IMPLEMENT_SET_HERE, openFlows, SET_HERE } from "./flows-test-support";

afterEach(cleanUp);

const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const flowsPage = () => section().querySelector<HTMLElement>("[data-repo-page=flows]")!;
const card = (step: string) => flowsPage().querySelector<HTMLElement>(`[data-step-card="${step}"]`)!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

test("the_flows_tab_lists_steps_in_five_groups", async () => {
  await openFlows();

  // Board 3.6: the flow tabs, Feature first, and + New flow in the tab row.
  expect([...flowsPage().querySelectorAll("[data-flow-tab]")].map((tab) => tab.textContent)).toEqual(["Feature", "Quick fix", "Quick task", "Research", "Brainstorm", "Review request"]);
  expect(within(flowsPage()).getByRole("button", { name: "+ New flow" })).toBeTruthy();
  const groups = [...flowsPage().querySelectorAll<HTMLElement>("[data-part=step-group]")];
  expect(groups.map((group) => group.querySelector("[data-part=group-label]")?.textContent)).toEqual(["Intake", "Plan", "Build", "Ship", "Finish"]);
  expect(groups.map((group) => [...group.querySelectorAll<HTMLElement>("[data-step-card]")].map((each) => each.dataset["stepCard"]))).toEqual([
    ["issue", "rate", "start", "claim"],
    ["design", "plan"],
    ["workspace", "implement", "checks", "review", "qa"],
    ["publish", "follow", "merge"],
    ["afterMerge", "cleanUp"],
  ]);
  // Each card: its number, name and one line.
  expect(card("plan").querySelector("[data-part=step-number]")?.textContent).toBe("5");
  expect(card("plan").querySelector("[data-part=step-name]")?.textContent).toBe("Plan");
  expect(card("plan").querySelector("[data-part=step-summary]")?.textContent).toBe("When the rating asks for a plan. 6 fields, about 120 words.");
  // Code flows have the dashed + YOUR STEP rows (D6).
  expect(flowsPage().querySelectorAll("[data-part=your-step]").length).toBeGreaterThan(0);
});

test("required_steps_show_required_not_a_switch", async () => {
  await openFlows();

  for (const step of ["issue", "rate", "workspace", "implement", "publish", "cleanUp"]) {
    expect(card(step).querySelector("[data-part=required]")?.textContent, step).toBe("Required");
    expect(within(card(step)).queryByRole("switch"), step).toBeNull();
  }
  expect(within(card("claim")).getByRole("switch", { name: "Step 4 Claim on the board" }).getAttribute("aria-checked")).toBe("true");
  expect(card("claim").querySelector("[data-part=required]")).toBeNull();
});

test("the_decides_chip_reads_auto_or_you", async () => {
  await openFlows();

  expect(card("claim").querySelector("[data-part=decides]")?.textContent).toBe("Auto");
  expect(card("plan").querySelector("[data-part=decides]")?.textContent).toBe("You");
  expect(card("merge").querySelector("[data-part=decides]")?.getAttribute("data-decides")).toBe("askMe");
  expect(card("checks").querySelector("[data-part=decides]")?.getAttribute("data-decides")).toBe("automatic");
});

test("a_value_not_default_shows_this_repo", async () => {
  await openFlows({ inbox: [flowsDoc(SET_HERE)] });

  expect(card("review").querySelector("[data-part=this-repo]")?.textContent).toBe("This repo");
  expect(card("implement").querySelector("[data-part=this-repo]")?.textContent).toBe("This repo");
  expect(card("checks").querySelector("[data-part=this-repo]")).toBeNull();
  // The header chip counts the values set here: step 7's instructions, step 9's options (the prompt is the prompt editor's).
  expect(flowsPage().querySelector("[data-part=changed-here]")?.textContent).toBe("Changed here: 2");
});

test("research_and_brainstorm_show_no_your_step_rows", async () => {
  await openFlows();

  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="research"]')!);
  expect(flowsPage().querySelectorAll("[data-part=your-step]")).toHaveLength(0);
  expect([...flowsPage().querySelectorAll<HTMLElement>("[data-step-card]")].map((each) => each.dataset["stepCard"])).toEqual(["issue", "rate", "start", "claim", "investigate", "report", "cleanUp"]);
  expect(card("investigate").querySelector("[data-part=step-number]")?.textContent).toBe("R1");

  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="brainstorm"]')!);
  expect(flowsPage().querySelectorAll("[data-part=your-step]")).toHaveLength(0);
  expect([...flowsPage().querySelectorAll<HTMLElement>("[data-step-card]")].map((each) => each.dataset["stepCard"])).toEqual(["start", "questions", "approaches", "shortDesign", "cleanUp"]);
});

test("a_setting_waits_for_apply", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  app.transport.showOnTake(flowCase("FlowsTab: a_setting_waits_for_apply"));

  await userEvent.click(within(card("claim")).getByRole("switch", { name: "Step 4 Claim on the board" }));
  // Staged: the switch is gold and the Apply bar counts it; nothing is sent yet.
  expect(within(card("claim")).getByRole("switch").getAttribute("aria-checked")).toBe("false");
  expect(bar()?.textContent).toMatch(/1 change not applied/);
  expect(flowsDocsSent(app)).toHaveLength(0);

  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const doc = flowsDocsSent(app)[0]!;
  // The whole layer goes back: the claim off, and what was set here before, its full prompt read back first.
  expect(doc.layer.flows["feature"]?.steps.claim?.on).toBe(false);
  expect(doc.layer.flows["feature"]?.steps.implement?.instructions).toBe("Use the rules in docs/clean-code.md.");
  expect(doc.layer.flows["feature"]?.steps.implement?.prompt).toBe("Implement the issue my way.");
  expect(doc.layer.flows["feature"]?.steps.review?.options?.kind).toBe("review");
  await waitFor(() => expect(card("claim").querySelector("[data-part=this-repo]")).toBeTruthy());
});

test("a flip keeps the full prompt set here: prompt.get reads it back before the doc goes", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });

  await userEvent.click(within(card("claim")).getByRole("switch", { name: "Step 4 Claim on the board" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const asked = app.transport.sent.filter((request) => request.type === "prompt.get");
  expect(asked.map((request) => request.type === "prompt.get" && [request.flow, request.step, request.which])).toEqual([["feature", "implement", "main"]]);
  // The fake engine still holds the prompt after the doc: a second read gives the same text.
  await waitFor(() => expect(bar()?.textContent).toMatch(/applied/));
});

test("a prompt that cannot be read back holds the Apply, with no doc sent", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.refuseNext("prompt.get", "not_found");

  await userEvent.click(within(card("claim")).getByRole("switch", { name: "Step 4 Claim on the board" }));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/could not be read back/));
  expect(bar()?.textContent).toMatch(/Feature step 7 Implement, tests first/);
  expect(flowsDocsSent(app)).toHaveLength(0);
});

test("a remote tab's doc carries step 2's shared value back", async () => {
  const shared: FlowLayer = { ...emptyLayer(), shared: { ...emptyPatch(), options: { kind: "rate", model: { class: "c3", effort: "high" }, access: "github", trusted: false } } };
  const app = await openFlows({ inbox: [flowsDoc(shared)], role: "remote" });

  await userEvent.click(within(card("claim")).getByRole("switch", { name: "Step 4 Claim on the board" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.shared?.options).toEqual({ kind: "rate", model: { class: "c3", effort: "high" }, access: "github", trusted: false });
});

test("the_phone_opens_deep_settings_in_a_sheet", async () => {
  await openFlows();
  await atWindow(PHONE_WINDOW, async () => {
    // Collapsed cards: no one-line summary on the phone; the switch and the decides chip change in place.
    expect(card("claim").querySelector("[data-part=step-summary]")).toBeNull();
    await userEvent.click(card("claim").querySelector<HTMLElement>("[data-part=decides]")!);
    expect(card("claim").querySelector("[data-part=decides]")?.textContent).toBe("You");
    expect(document.querySelector("[data-part=step-sheet]")?.hasAttribute("open") ?? false).toBe(false);
    // The card's name opens the step's deep settings in a sheet.
    await userEvent.click(card("review").querySelector<HTMLElement>("[data-action=open-step]")!);
    const sheet = await waitFor(() => {
      const open = document.querySelector<HTMLDialogElement>("dialog[data-part=step-sheet]");
      expect(open?.open).toBe(true);
      return open!;
    });
    expect(within(sheet).getByRole("heading", { name: /Step 9 Review/ })).toBeTruthy();
    expect(sheet.querySelector("[data-part=step-panel]")).toBeTruthy();
  });
});

test("on a phone the flow tabs are one row that scrolls sideways, and the tools sit behind one Tools fold (Ruling R43)", async () => {
  await openFlows({ inbox: [flowsDoc({ ...emptyLayer(), flows: { fdocs: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } })] });
  const page = () => document.querySelector<HTMLElement>("[data-repo-page=flows]")!;
  const tools = () => page().querySelector<HTMLElement>("[data-part=flow-tools]")!;
  // The desktop: the tools show, and no fold.
  expect(tools().checkVisibility()).toBe(true);
  expect(within(page()).queryByRole("button", { name: "Show the tools" })?.checkVisibility() ?? false).toBe(false);
  await atWindow(PHONE_WINDOW, async () => {
    const tabs = within(page()).getAllByRole("tab").filter((tab) => tab.dataset["flowTab"] !== undefined);
    expect(tabs).toHaveLength(7);
    expect(new Set(tabs.map((tab) => Math.round(tab.getBoundingClientRect().top))).size, "one row").toBe(1);
    expect(tools().checkVisibility()).toBe(false);
    // Parity N2: the fold's words say what a press does.
    const fold = within(page()).getByRole("button", { name: "Show the tools" });
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    await userEvent.click(fold);
    expect(tools().checkVisibility()).toBe(true);
    expect(within(page()).getByRole("button", { name: "Hide the tools" }).getAttribute("aria-expanded")).toBe("true");
    expect(page().scrollWidth, "the page does not scroll sideways").toBeLessThanOrEqual(page().clientWidth + 1);
  });
});

test("a step's name is never cut, on a phone or at 1280, and the chips never cover the summary (parity M2, board 3.6)", async () => {
  await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  for (const size of [PHONE_WINDOW, [1280, 800] as const]) {
    await atWindow(size, async () => {
      const cards = [...document.querySelectorAll<HTMLElement>("[data-repo-page=flows] [data-step-card]")];
      expect(cards.length).toBeGreaterThan(10);
      for (const card of cards) {
        const name = card.querySelector<HTMLElement>("[data-part=step-name]")!;
        expect(name.scrollWidth, `${name.textContent} at ${size[0]}`).toBeLessThanOrEqual(name.clientWidth + 1);
        const summary = card.querySelector<HTMLElement>("[data-part=step-summary]");
        const aside = card.lastElementChild!;
        if (summary !== null) {
          expect(summary.getBoundingClientRect().right, `${name.textContent}'s summary at ${size[0]}`).toBeLessThanOrEqual(aside.getBoundingClientRect().left + 1);
        }
      }
    });
  }
});

test("+ New flow copies the selected flow under a typed name, at once", async () => {
  const app = await openFlows();

  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="quick-fix"]')!);
  await userEvent.click(within(flowsPage()).getByRole("button", { name: "+ New flow" }));
  await userEvent.type(within(flowsPage()).getByRole("textbox", { name: "New flow's name" }), "Docs only");
  await userEvent.click(within(flowsPage()).getByRole("button", { name: "Add flow" }));

  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  // Its id is minted once, `f` and 12 random characters (Ruling R32): never a counter.
  const [id = "", flow] = Object.entries(flowsDocsSent(app)[0]!.layer.flows).find(([each]) => !["feature", "quick-fix", "quick-task", "research", "brainstorm"].includes(each)) ?? [];
  expect(id).toMatch(/^f[0-9a-z]{12}$/);
  expect(flow?.name).toBe("Docs only");
  expect(flow?.kind).toBe("code");
  // A copy of Quick fix: its values SET HERE (D24), its plan card three fields.
  expect(flow?.steps.plan?.options).toMatchObject({ kind: "plan", wordLimit: 57 });
  // The engine then lists it (`flow::flows_of`); a user flow's tab from the engine's view: the tests of DOCS_ONLY below.
});

const DOCS_ONLY: FlowLayer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };

test("a user flow's menu deletes it after a confirm, at once (Ruling R5)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(DOCS_ONLY)] });
  app.transport.showOnTake(flowCase("FlowsTab: a user flow's menu deletes it after a confirm, at once (Ruling R5)"));
  // A built-in flow has no Delete flow.
  expect(flowsPage().querySelector("[data-action=flow-menu]")).toBeNull();
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="f1"]')!);
  await userEvent.click(flowsPage().querySelector<HTMLElement>("[data-action=flow-menu]")!);
  await userEvent.click(within(flowsPage()).getByRole("button", { name: "Delete flow" }));
  const confirm = [...document.querySelectorAll<HTMLElement>("dialog[open]")].at(-1)!;
  expect(confirm.textContent).toMatch(/Delete the flow Docs only\?/);
  await userEvent.click(confirm.querySelector<HTMLElement>("[data-action=confirm]")!);
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const layer = flowsDocsSent(app)[0]!.layer;
  expect([layer.deleted, layer.flows["f1"]]).toEqual([["f1"], undefined]);
  await waitFor(() => expect(flowsPage().querySelector('[data-flow-tab="f1"]')).toBeNull());
});

test("a staged edit of a deleted flow leaves the draft: the Apply bar holds no line for it (Task 14's carry)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(DOCS_ONLY)] });
  // The engine's views once the delete is taken: the same as the menu's delete above.
  app.transport.showOnTake(flowCase("FlowsTab: a user flow's menu deletes it after a confirm, at once (Ruling R5)"));
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="f1"]')!);
  // A switch of the user flow staged, then the flow deleted.
  await userEvent.click(within(card("claim")).getByRole("switch", { name: "Step 4 Claim on the board" }));
  await waitFor(() => expect(bar()?.textContent).toMatch(/Claim on the board/));
  await userEvent.click(flowsPage().querySelector<HTMLElement>("[data-action=flow-menu]")!);
  await userEvent.click(within(flowsPage()).getByRole("button", { name: "Delete flow" }));
  await userEvent.click([...document.querySelectorAll<HTMLElement>("dialog[open]")].at(-1)!.querySelector<HTMLElement>("[data-action=confirm]")!);

  await waitFor(() => expect(flowsPage().querySelector('[data-flow-tab="f1"]')).toBeNull());
  await waitFor(() => expect(bar()?.textContent ?? "").not.toMatch(/Docs only|Claim on the board/));
});

test("Delete flow is refused, with the reason, while a label rule names the flow (Ruling R5, D3)", async () => {
  const app = await openFlows({ inbox: [flowsDoc({ ...DOCS_ONLY, labelRules: [{ label: "docs", flow: "f1" }] })] });
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="f1"]')!);
  await userEvent.click(flowsPage().querySelector<HTMLElement>("[data-action=flow-menu]")!);
  await userEvent.click(within(flowsPage()).getByRole("button", { name: "Delete flow" }));
  // The HUD refuses in its own words before anything goes: no confirm, no doc.
  expect(flowsPage().querySelector("[data-part=delete-flow-refused]")?.textContent).toBe("Docs only cannot be deleted: the label rule 'docs' names it. Change the rule first.");
  expect([...document.querySelectorAll("dialog[open]")]).toHaveLength(1);
  expect(flowsDocsSent(app)).toHaveLength(0);
});

test("a remote tab has no Delete flow (D17)", async () => {
  await openFlows({ inbox: [flowsDoc(DOCS_ONLY)], role: "remote" });
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="f1"]')!);
  expect(flowsPage().querySelector("[data-action=flow-menu]")).toBeNull();
});

test("+ New flow copies the source's full prompts, read back first (D24)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });

  await userEvent.click(within(flowsPage()).getByRole("button", { name: "+ New flow" }));
  await userEvent.type(within(flowsPage()).getByRole("textbox", { name: "New flow's name" }), "Docs only");
  await userEvent.click(within(flowsPage()).getByRole("button", { name: "Add flow" }));

  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const layer = flowsDocsSent(app)[0]!.layer;
  const copy = Object.entries(layer.flows).find(([, patch]) => patch.name === "Docs only")?.[1];
  expect(copy?.steps.implement?.prompt).toBe("Implement the issue my way.");
  // Feature's own prompt stays too.
  expect(layer.flows["feature"]?.steps.implement?.prompt).toBe("Implement the issue my way.");
});

test("the Review request tab (board R.9): V1 and V2 first, each group says when its steps run", async () => {
  await openFlows();
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="review-request"]')!);

  const groups = [...flowsPage().querySelectorAll<HTMLElement>("[data-part=step-group]")];
  expect(groups.map((group) => [group.querySelector("[data-part=group-label]")?.textContent, group.querySelector("[data-part=group-note]")?.textContent ?? null])).toEqual([
    ["Read", "Always"],
    ["Take over", "Runs only on a take-over"],
    ["Ship", "After your approval or a take-over"],
    ["Finish", null],
  ]);
  expect(groups.map((group) => [...group.querySelectorAll<HTMLElement>("[data-part=step-number]")].map((each) => each.textContent))).toEqual([["V1", "V2"], ["1", "6", "7", "8", "11"], ["12", "13"], ["15"]]);
  expect(card("sendReview").querySelector("[data-part=step-summary]")?.textContent).toBe("Sends your answer to GitHub, tied to the commit that was read.");
  expect(card("sendReview").querySelector("[data-part=decides]")?.textContent).toBe("You");
  // A fixed kind: no own steps and no user copy (board R.9's FIXED note: the engine refuses both).
  expect(flowsPage().querySelectorAll("[data-part=your-step]")).toHaveLength(0);
  expect(within(flowsPage()).queryByRole("button", { name: "+ New flow" })).toBeNull();
  // No issue may take this flow: no preview on one. Each row says when it runs, in board R.9's words.
  expect(flowsPage().querySelector("[data-action=tool-preview]")).toBeNull();
  expect(card("publish").querySelector("[data-part=step-name]")?.textContent).toBe("Publish");
  expect(card("publish").querySelector("[data-part=run-when]")?.textContent).toBe("on a take-over");
  expect(card("cleanUp").querySelector("[data-part=run-when]")?.textContent).toBe("always");

  // V2's panel: who decides, and the line that says where Automatic is set.
  await userEvent.click(card("sendReview").querySelector<HTMLElement>("[data-action=open-step]")!);
  const panel = flowsPage().querySelector<HTMLElement>("[data-part=step-panel]")!;
  const decides = within(panel).getByRole("radiogroup", { name: "Who decides" });
  expect(within(decides).getByRole("radio", { name: /Automatic/ }).hasAttribute("disabled")).toBe(false);
  // Board R.9 draws the rule as a plain muted line under the choice, not the row's mono note.
  const note = panel.querySelector<HTMLElement>("[data-part=decides-note]")!;
  expect(note.textContent).toBe("Automatic is set only here: on the desktop, in this repository's layer. A phone, a flow file and My defaults cannot set it. The same holds for Publish, Follow CI and Merge in this flow.");
  expect(getComputedStyle(note).textTransform).toBe("none");
  expect(panel.textContent).toContain("A deep review's draft always waits for your press, also on Automatic.");
});

test("a paired device's Review request tab keeps Send review on Ask me: Automatic is set at the desktop", async () => {
  await openFlows({ role: "remote" });
  await userEvent.click(flowsPage().querySelector<HTMLElement>('[data-flow-tab="review-request"]')!);
  await userEvent.click(card("sendReview").querySelector<HTMLElement>("[data-action=open-step]")!);
  const panel = flowsPage().querySelector<HTMLElement>("[data-part=step-panel]")!;
  const decides = within(panel).getByRole("radiogroup", { name: "Who decides" });
  expect(within(decides).getByRole("radio", { name: /Automatic/ }).hasAttribute("disabled")).toBe(true);
  expect(within(decides).getByRole("radio", { name: /Ask me/ }).getAttribute("aria-checked")).toBe("true");
  expect(panel.querySelector("[data-part=decides-note]")?.textContent).toBe("Stays Ask me here: Automatic is set only on the desktop, in a repository's own layer.");
});
