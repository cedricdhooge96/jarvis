import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { OwnStep } from "../../protocol/generated/OwnStep";
import { emptyFlowPatch, emptyLayer } from "../../model/flowLayers";
import { GATEWAY_OFF } from "../../transport/fixture";
import { cleanUp, flowsDoc, flowsDocsSent, IMPLEMENT_SET_HERE, openFlows, SET_HERE } from "./flows-test-support";

afterEach(cleanUp);

const flowsPage = () => document.querySelector<HTMLElement>("[data-repo-page=flows]")!;
const panel = () => flowsPage().querySelector<HTMLElement>("[data-part=step-panel]")!;
const row = (name: string) => within(panel()).getByRole("group", { name });
const card = (key: string) => flowsPage().querySelector<HTMLElement>(`[data-step-card="${key}"]`)!;
const slot = (point: string) => flowsPage().querySelector<HTMLElement>(`[data-part=your-step][data-point="${point}"]`)!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

/** A command step "Lint" after implement, as a taken doc holds it. */
const LINT: OwnStep = {
  id: "o1",
  point: "afterImplement",
  kind: { kind: "command", command: "npm run lint" },
  name: "Lint",
  settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "checks", fixRounds: 3 } },
};
const WITH_LINT: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), own: [LINT] } } };

/** Opens the new-step editor of the + YOUR STEP row at `point`. */
async function addAt(point: string): Promise<void> {
  await userEvent.click(within(slot(point)).getByRole("button"));
  await waitFor(() => expect(panel().dataset["own"]).toBe("new"));
}

test("your_step_offers_only_the_types_its_point_allows", async () => {
  await openFlows();

  // After the plan (D13): no worktree yet, so no command, no session agent and no review; a fresh agent and a gate work.
  await addAt("after the plan");
  const types = within(row("Type"));
  for (const name of ["Command", "Agent · the session", "Review"]) {
    expect(types.getByRole("radio", { name }).hasAttribute("disabled"), name).toBe(true);
  }
  for (const name of ["Agent · fresh, read only", "Gate"]) {
    expect(types.getByRole("radio", { name }).hasAttribute("disabled"), name).toBe(false);
  }
  // The reason is in words under the row, not a struck word alone (the pick's change 1).
  expect(row("Type").querySelector("[data-part=type-reasons]")?.textContent).toMatch(/After the plan there is no worktree yet/);
  expect(within(row("Type")).getByRole("radio", { name: "Agent · fresh, read only" }).getAttribute("aria-checked")).toBe("true");

  // After implement: every type.
  await userEvent.click(within(panel()).getByRole("button", { name: "Cancel" }));
  await addAt("after implement");
  for (const name of ["Command", "Agent · the session", "Agent · fresh, read only", "Review", "Gate"]) {
    expect(within(row("Type")).getByRole("radio", { name }).hasAttribute("disabled"), name).toBe(false);
  }
  // A point the type does not allow is disabled too, with its reason.
  await userEvent.click(within(row("Type")).getByRole("radio", { name: "Command" }));
  expect(within(row("Where it runs")).getByRole("radio", { name: "After the merge" }).hasAttribute("disabled")).toBe(true);
  expect(row("Where it runs").querySelector("[data-part=point-reasons]")?.textContent).toMatch(/After the merge the PR is merged/);
});

test("another + YOUR STEP row while the editor is open starts at its own point", async () => {
  await openFlows();
  await addAt("after the plan");
  expect(panel().querySelector("[data-part=own-refusal]")?.textContent).toBe("Add step waits: name your step.");

  await userEvent.click(within(slot("after implement")).getByRole("button"));
  await waitFor(() => expect(within(row("Where it runs")).getByRole("radio", { name: "After implement" }).getAttribute("aria-checked")).toBe("true"));
  expect(within(row("Type")).getByRole("radio", { name: "Command" }).hasAttribute("disabled")).toBe(false);
});

test("an_own_command_shows_as_yours_7a", async () => {
  const app = await openFlows();
  await addAt("after implement");

  await userEvent.click(within(row("Type")).getByRole("radio", { name: "Command" }));
  await userEvent.type(within(row("Name")).getByRole("textbox"), "Lint");
  await userEvent.type(within(row("Command")).getByRole("textbox"), "npm run lint");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add step 7a" }));

  // Staged: the violet card after step 7, numbered from its place (D14), with the Yours chip and its command. Its id
  // is minted by the HUD, `o` and 12 random characters (Ruling R33), never a counter.
  const order = () => [...flowsPage().querySelectorAll<HTMLElement>("[data-step-card]")].map((each) => each.dataset["stepCard"] ?? "");
  const id = await waitFor(() => {
    const after = order()[order().indexOf("implement") + 1] ?? "";
    expect(after).toMatch(/^o[0-9a-z]{12}$/);
    return after;
  });
  expect(card(id).querySelector("[data-part=step-number]")?.textContent).toBe("7a");
  expect(card(id).querySelector("[data-part=yours]")?.textContent).toBe("Yours");
  expect(card(id).querySelector("[data-part=step-summary]")?.textContent).toBe("npm run lint");
  expect(order().slice(order().indexOf("implement"), order().indexOf("implement") + 3)).toEqual(["implement", id, "checks"]);
  expect(flowsDocsSent(app)).toHaveLength(0);

  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const layer = flowsDocsSent(app)[0]!.layer;
  expect(layer.flows["feature"]?.own).toEqual([
    {
      id,
      point: "afterImplement",
      kind: { kind: "command", command: "npm run lint" },
      name: "Lint",
      settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "checks", fixRounds: 3 } },
    },
  ]);
  // No layer keeps an own-step counter (Ruling R33).
  expect("ownIds" in layer).toBe(false);
  // Taken, the engine numbers it 7a too.
  await waitFor(() => expect(bar()?.textContent).toMatch(/applied/));
  expect(card(id).querySelector("[data-part=step-number]")?.textContent).toBe("7a");
});

test("a_command_with_a_shell_sign_is_refused_inline", async () => {
  await openFlows();
  await addAt("before the PR");

  await userEvent.click(within(row("Type")).getByRole("radio", { name: "Command" }));
  await userEvent.type(within(row("Name")).getByRole("textbox"), "Audit");
  await userEvent.type(within(row("Command")).getByRole("textbox"), "npm audit | tee out.txt");

  expect(row("Command").textContent).toMatch(/`\|` is a shell sign, and the command runs with no shell/);
  const add = within(panel()).getByRole("button", { name: /^Add step/ });
  expect(add.getAttribute("aria-disabled") === "true" || add.hasAttribute("disabled")).toBe(true);
  await userEvent.clear(within(row("Command")).getByRole("textbox"));
  await userEvent.type(within(row("Command")).getByRole("textbox"), "npm audit");
  expect(row("Command").textContent).not.toMatch(/shell sign/);
  expect(add.getAttribute("aria-disabled") === "true" || add.hasAttribute("disabled")).toBe(false);
});

test("an existing own step saves as the built-in panel does, its type a read-only chip, and Delete step asks first", async () => {
  const app = await openFlows({ inbox: [flowsDoc(WITH_LINT)] });
  await userEvent.click(card("o1").querySelector<HTMLElement>("[data-action=open-step]")!);
  await waitFor(() => expect(panel().dataset["step"]).toBe("o1"));

  // The pick's change 2: the type is a chip on an existing step.
  expect(within(row("Type")).queryByRole("radio")).toBeNull();
  expect(row("Type").textContent).toMatch(/Command/);
  // A change stages the step at once, as the built-in panel's values.
  await userEvent.click(within(row("If it fails")).getByRole("radio", { name: "Retry" }));
  expect(bar()?.textContent).toMatch(/1 change not applied/);
  await userEvent.click(panel().querySelector<HTMLElement>("[data-action=delete-own-step]")!);
  const confirm = [...document.querySelectorAll<HTMLElement>("dialog[open]")].at(-1)!;
  expect(confirm.textContent).toMatch(/Delete step 7a Lint\?/);
  await userEvent.click(confirm.querySelector<HTMLElement>("[data-action=confirm]")!);
  await waitFor(() => expect(flowsPage().querySelector('[data-step-card="o1"]')).toBeNull());
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.own).toEqual([]);
});

test("an agent step has a Model row, a command none (D13: a fresh agent runs on the step's model)", async () => {
  await openFlows();
  await addAt("after implement");
  await userEvent.click(within(row("Type")).getByRole("radio", { name: "Command" }));
  expect(within(panel()).queryByRole("group", { name: "Model" })).toBeNull();
  await userEvent.click(within(row("Type")).getByRole("radio", { name: "Agent · fresh, read only" }));
  expect(within(row("Model")).getByRole("combobox")).toBeTruthy();
});

test("adding an own step carries a full prompt set here back (Ruling R4)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await addAt("after implement");
  await userEvent.click(within(row("Type")).getByRole("radio", { name: "Gate" }));
  await userEvent.type(within(row("Name")).getByRole("textbox"), "Ready?");
  await userEvent.type(within(row("Question")).getByRole("textbox"), "Is it ready for the PR?");
  await userEvent.click(within(panel()).getByRole("button", { name: /^Add step/ }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const feature = flowsDocsSent(app)[0]!.layer.flows["feature"];
  expect([feature?.own?.[0]?.name, feature?.steps.implement?.prompt]).toEqual(["Ready?", "Implement the issue my way."]);
});

test("issue #10: with the desktop's switch on, a remote tab changes an own step's command and adds one, as the desktop does", async () => {
  const app = await openFlows({ inbox: [flowsDoc(WITH_LINT)], role: "remote", gateway: { ...GATEWAY_OFF, enabled: true, listening: true, devicesChangeWhatRuns: true } });

  expect(within(slot("after implement")).getByRole("button")).toBeTruthy();
  await userEvent.click(card("o1").querySelector<HTMLElement>("[data-action=open-step]")!);
  await waitFor(() => expect(panel().dataset["step"]).toBe("o1"));
  expect(panel().querySelector("[data-part=own-lock]")).toBeNull();
  const command = within(row("Command")).getByRole("textbox");
  await userEvent.clear(command);
  await userEvent.type(command, "npm run lint:all");
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.own?.[0]?.kind).toEqual({ kind: "command", command: "npm run lint:all" });
});

test("a_remote_tab_cannot_add_or_delete_an_own_step", async () => {
  const app = await openFlows({ inbox: [flowsDoc(WITH_LINT)], role: "remote" });

  // The dashed rows say where to add one, and do not open (D17).
  expect(slot("after implement").textContent).toBe("+ Your step · at the desktop");
  expect(within(slot("after implement")).queryByRole("button")).toBeNull();

  await userEvent.click(card("o1").querySelector<HTMLElement>("[data-action=open-step]")!);
  await waitFor(() => expect(panel().dataset["step"]).toBe("o1"));
  // What runs is read only, with one lock line; no Delete step.
  expect(panel().querySelector("[data-part=own-lock]")?.textContent).toBe("Type, name, command and point change at the desktop.");
  expect(within(row("Command")).queryByRole("textbox")).toBeNull();
  expect(row("Command").querySelector("[data-part=read-only-value]")?.textContent).toBe("npm run lint");
  expect(within(row("Name")).queryByRole("textbox")).toBeNull();
  expect(within(row("Where it runs")).queryByRole("radio")).toBeNull();
  expect(within(panel()).queryByRole("button", { name: "Delete step" })).toBeNull();
  // The switches and choices stay the remote tab's: its doc goes.
  await userEvent.click(within(row("If it fails")).getByRole("radio", { name: "Retry" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.own?.[0]?.settings.ifFails).toBe("retry");
  await waitFor(() => expect(bar()?.textContent).toMatch(/applied/));
});

test("a change to an own step turns only that value gold, and the Apply bar names it (parity M1)", async () => {
  await openFlows({ inbox: [flowsDoc(WITH_LINT)] });
  await userEvent.click(card("o1").querySelector<HTMLElement>("[data-action=open-step]")!);
  await waitFor(() => expect(panel().dataset["step"]).toBe("o1"));

  await userEvent.click(within(row("Who decides")).getByRole("radio", { name: "Ask me" }));

  const gold = "rgb(23, 19, 10)";
  expect(getComputedStyle(row("Who decides")).backgroundColor).toBe(gold);
  for (const name of ["On", "Fix rounds", "If it fails"]) {
    expect(getComputedStyle(row(name)).backgroundColor, name).not.toBe(gold);
  }
  // "If it fails" keeps its live tone: its chosen Stop is not gold.
  expect(getComputedStyle(within(row("If it fails")).getByRole("radio", { name: "Stop" })).color).not.toBe("rgb(242, 184, 75)");
  expect(bar()?.textContent).toContain("Lint: who decides Automatic → Ask me");
});
