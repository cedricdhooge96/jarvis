import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { flowCase } from "../../transport/fixtureViews";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { Request } from "../../protocol/generated/Request";
import { DESKTOP_WINDOW, mountApp, openSettings, resizeWindow, SAMPLES, seeded, settingsDialog, type Mounted } from "../test-support";
import { cleanUp, promptAt, SITE } from "./flows-test-support";
import { GATEWAY_OFF } from "../../transport/fixture";

afterEach(cleanUp);

const mine = () => document.querySelector<HTMLElement>("[data-part=my-defaults]")!;
const repositories = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

/** A taken `myDefaults` doc with `fields`. */
const mineDoc = (fields: Record<string, unknown>, at = "2026-11-18T09:20:00.000Z"): InboxEntry => ({ id: `${Date.parse(at)}-myDefaults-a`, kind: "myDefaults", at, doneAt: at, note: null, ...fields }) as InboxEntry;

const mineDocsSent = (app: Mounted) =>
  app.transport.sent.flatMap((request: Request) => (request.type === "inbox.add" && request.doc.kind === "myDefaults" ? [request.doc as Extract<InboxDoc, { kind: "myDefaults" }>] : []));

async function mount(inbox: InboxEntry[] = [], role: "desktop" | "remote" = "desktop"): Promise<Mounted> {
  await resizeWindow(DESKTOP_WINDOW);
  return mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE, inbox }), role });
}

test("my_defaults_holds_flows_permissions_and_models", async () => {
  const app = await mount();
  app.transport.showOnTake(flowCase("MyDefaultsSection: my_defaults_holds_flows_permissions_and_models"));
  await openSettings("myDefaults");
  await waitFor(() => expect(mine()).toBeTruthy());

  // Board 3.11's page with three tabs (D23).
  expect([...mine().querySelectorAll("[data-mine-page-tab]")].map((tab) => tab.textContent)).toEqual(["Flows", "Permissions", "Models"]);
  // Flows: board 3.6's builder, the same step list.
  expect(mine().querySelector("[data-mine-page=flows] [data-step-card=plan]")).toBeTruthy();
  await userEvent.click(within(mine()).getByRole("tab", { name: "Permissions" }));
  expect(within(mine()).getByRole("group", { name: "Mode" })).toBeTruthy();
  await userEvent.click(within(mine()).getByRole("tab", { name: "Models" }));
  const ceiling = within(mine()).getByRole("group", { name: "Highest model" });
  expect(ceiling.querySelector("[data-part=source]")?.textContent).toBe("Default");

  // A change waits for Apply, then goes as one myDefaults doc.
  await userEvent.click(within(ceiling).getByRole("radio", { name: "opus, medium" }));
  expect(mineDocsSent(app)).toHaveLength(0);
  await apply();
  await waitFor(() => expect(mineDocsSent(app)).toHaveLength(1));
  expect(mineDocsSent(app)[0]!.workerCeiling).toBe("c3/medium");
  await waitFor(() => expect(within(mine()).getByRole("group", { name: "Highest model" }).querySelector("[data-part=source]")?.textContent).toBe("My default"));
});

test("an_allow_list_entry_in_my_defaults_reads_my_default", async () => {
  const entry = { text: "pnpm install", match: "exact", granted: true, source: "setHere" };
  const setup: InboxEntry = {
    id: "1795427400000-repoSetup-site",
    kind: "repoSetup",
    repo: "acme/site",
    rows: { install: null, checks: null, parts: null, devServer: null, filesToCopy: null, prTemplate: null, reviewers: null, board: null, permissionMode: null, allowList: [entry, { text: "pnpm test", match: "exact", granted: true, source: "setHere" }] },
    at: "2026-11-18T09:30:00.000Z",
    doneAt: "2026-11-18T09:30:00.000Z",
    note: null,
  } as InboxEntry;
  await mount([mineDoc({ allowList: [entry] }), setup]);
  await openSettings("repositories");
  await waitFor(() => expect(repositories().querySelector("[data-repo-page=setup]")).toBeTruthy());
  await userEvent.click(within(repositories()).getByRole("tab", { name: "Permissions" }));

  // D16: the chip is computed per entry: My defaults' list holds pnpm install.
  const chips = [...repositories().querySelectorAll<HTMLElement>("[data-repo-page=permissions] [data-entry]")].map((row) => [row.querySelector("[data-part=entry-text]")?.textContent, row.querySelector("[data-part=source]")?.textContent]);
  expect(chips).toEqual([
    ["pnpm install", "My default"],
    ["pnpm test", "Set here"],
  ]);
});

test("the Models tab: My defaults' bound reads MY DEFAULT, and the rater's model is step 2's", async () => {
  await mount([mineDoc({ workerCeiling: "c2/high" })]);
  await openSettings("repositories");
  await waitFor(() => expect(repositories().querySelector("[data-repo-page=setup]")).toBeTruthy());
  await userEvent.click(within(repositories()).getByRole("tab", { name: "Models" }));
  const models = repositories().querySelector<HTMLElement>("[data-repo-page=models]")!;

  expect(within(models).getByRole("group", { name: "Highest model" }).querySelector("[data-part=source]")?.textContent).toBe("My default");
  // D20: the rater's model, read only, with the link to step 2.
  const rater = models.querySelector<HTMLElement>("[data-part=rater-model]")!;
  expect(rater.textContent).toMatch(/Model for rating.*sonnet, high/);
  await userEvent.click(within(rater).getByRole("button", { name: "Set in Rate and ask" }));
  await waitFor(() => expect(repositories().querySelector<HTMLElement>("[data-repo-page=flows]")?.hidden).toBe(false));
  expect(repositories().querySelector<HTMLElement>("[data-part=step-panel]")?.dataset["step"]).toBe("rate");
});

test("a remote tab reads My defaults' mode and list, and may only lower the highest model", async () => {
  await mount([], "remote");
  await openSettings("myDefaults");
  await waitFor(() => expect(mine()).toBeTruthy());
  await userEvent.click(within(mine()).getByRole("tab", { name: "Permissions" }));
  expect(within(within(mine()).getByRole("group", { name: "Mode" })).queryAllByRole("radio")).toHaveLength(0);
  await userEvent.click(within(mine()).getByRole("tab", { name: "Models" }));
  expect(within(within(mine()).getByRole("group", { name: "Highest model" })).getAllByRole("radio").map((radio) => radio.textContent?.replace(/^✓ /, ""))).toEqual(["haiku, medium", "sonnet, medium", "sonnet, high", "opus, medium", "opus, high"]);
});

test("issue #10 follow-up: with the desktop's switch on, a remote tab changes My defaults' mode and raises its highest model", async () => {
  await resizeWindow(DESKTOP_WINDOW);
  const app = mountApp({
    fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE, inbox: [] }),
    role: "remote",
    gateway: { ...GATEWAY_OFF, devicesChangeWhatRuns: true },
  });
  await openSettings("myDefaults");
  await waitFor(() => expect(mine()).toBeTruthy());
  await userEvent.click(within(mine()).getByRole("tab", { name: "Permissions" }));
  await userEvent.click(within(within(mine()).getByRole("group", { name: "Mode" })).getByRole("radio", { name: /Ask for every command/ }));
  await userEvent.click(within(mine()).getByRole("tab", { name: "Models" }));
  const highest = within(within(mine()).getByRole("group", { name: "Highest model" })).getAllByRole("radio").map((radio) => radio.textContent?.replace(/^✓ /, ""));
  expect(highest).toContain("fable, high");
  await apply();
  await waitFor(() => expect(mineDocsSent(app)).toHaveLength(1));
  expect(mineDocsSent(app)[0]!.permissionMode).toBe("ask");
});

test("a My defaults Apply carries its full prompt back: prompt.get reads My defaults' own text (Task 10)", async () => {
  const flows = { shared: null, flows: { feature: { name: null, kind: null, own: null, steps: { implement: { on: null, decides: null, model: null, instructions: null, prompt: "Mine.", runWhen: null, ifFails: null, options: null } } } }, labelRules: null, deleted: [] };
  const app = await mount([mineDoc({ flows })]);
  app.transport.setReply("prompt.get", { ok: true, result: promptAt("Mine.", "myDefault") }, { repo: "@mine" });
  await openSettings("myDefaults");
  await waitFor(() => expect(mine()).toBeTruthy());
  await userEvent.click(within(mine()).getByRole("tab", { name: "Models" }));
  await userEvent.click(within(within(mine()).getByRole("group", { name: "Highest model" })).getByRole("radio", { name: "opus, medium" }));
  await apply();
  await waitFor(() => expect(mineDocsSent(app)).toHaveLength(1));
  expect(mineDocsSent(app)[0]!.flows?.flows["feature"]?.steps.implement?.prompt).toBe("Mine.");
});

test("no_skills_section", async () => {
  await mount();
  await openSettings();
  const labels = [...settingsDialog().querySelectorAll("[data-action=open-section] [data-part=label]")].map((label) => label.textContent);
  expect(labels).toEqual(["Machines", "Repositories", "My defaults", "Limits and usage", "Remote HUD", "About", "Quit"]);
  expect(labels).not.toContain("Skills");
});
