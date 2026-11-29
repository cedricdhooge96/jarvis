import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Request } from "../protocol/generated/Request";
import { mountApp, openSettings, SAMPLES, seeded, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const rowOf = (repo: string) => section().querySelector<HTMLElement>(`[data-repo="${repo}"]`)!;
const settingOf = (repo: string, key: string) => rowOf(repo).querySelector<HTMLElement>(`[data-setting="${key}"]`)!;
const sourceOf = (repo: string, key: string) => rowOf(repo).querySelector<HTMLElement>(`[data-source-of="${key}"]`)?.textContent ?? null;
const checked = (repo: string, key: string) => within(settingOf(repo, key)).getByRole("radio", { checked: true }).textContent?.replace(/^✓ /, "");
const markOf = (repo: string, label: string) => within(rowOf(repo)).getByRole("group", { name: label }).querySelector("[data-part=staged-mark], [data-part=mark]")!.textContent;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

/** The repoSettings docs the HUD sent. */
const sentDocs = (app: Mounted) =>
  app.transport.sent.flatMap((request: Request) =>
    request.type === "inbox.add" && request.doc.kind === "repoSettings" ? [request.doc as Extract<InboxDoc, { kind: "repoSettings" }>] : [],
  );

/** Mounts the HUD on the `working` fixture (a Run on acme/demo) and opens Settings' Repositories. */
async function openRepositories(fixture: NonNullable<Parameters<typeof mountApp>[0]>["fixture"] = "working"): Promise<Mounted> {
  const app = mountApp({ fixture });
  await waitFor(() => expect(screen.getByTestId("settings")).toBeTruthy());
  await openSettings("repositories");
  await waitFor(() => expect(section()).toBeTruthy());
  return app;
}

/** A taken `repoSettings` doc of acme/demo with `fields`. */
const repoDoc = (fields: Record<string, unknown>, at = "2026-10-28T09:00:00.000Z"): InboxEntry =>
  ({ id: `${Date.parse(at)}-repoSettings-acmedemo`, kind: "repoSettings", repo: "acme/demo", at, doneAt: at, note: null, ...fields }) as InboxEntry;

/** The sample Run on acme/demo, live, with `inbox`. */
const withRepoDocs = (...inbox: InboxEntry[]) => seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/demo"] }, inbox });

const hintOf = (repo: string, label: string) => within(rowOf(repo)).getByRole("group", { name: label }).querySelector("[data-part=hint]")?.textContent ?? "";
const optionsOf = (repo: string, key: string) => within(settingOf(repo, key)).getAllByRole("radio").map((radio) => radio.textContent?.replace(/^✓ /, ""));
/** Shows the repository's Models tab: the Workers' rows (board 3.12). */
const openModels = () => userEvent.click(within(section()).getByRole("tab", { name: "Models" }));

test("it_shows_the_floor_and_the_ceiling_per_repository_with_their_source", async () => {
  await openRepositories();
  expect(within(section()).getByRole("heading", { name: "Repositories" })).toBeTruthy();
  expect([...section().querySelectorAll<HTMLElement>("[data-repo]")].map((row) => row.dataset["repo"])).toEqual(["acme/demo"]);
  // User-flow P4: the five rules and the rater's model, effort and access moved into the flows' steps; the Workers'
  // floor and ceiling stay, on the Models tab.
  expect(rowOf("acme/demo").querySelectorAll("[role=radiogroup][data-setting]")).toHaveLength(2);
  for (const moved of ["newItems", "conflict", "prGate", "raterClass", "raterAccess"]) {
    expect(settingOf("acme/demo", moved), moved).toBeNull();
  }
  expect(rowOf("acme/demo").querySelector("[role=switch][data-setting-tick]")).toBeNull();
  await openModels();
  expect(screen.getByRole("radiogroup", { name: "Lowest model" })).toBe(settingOf("acme/demo", "workerFloor"));
  expect(checked("acme/demo", "workerFloor")).toBe("haiku, medium");
  expect(checked("acme/demo", "workerCeiling")).toBe("opus, high");
  for (const key of ["workerFloor", "workerCeiling"]) {
    expect(sourceOf("acme/demo", key)).toBe("default");
  }
  expect(section().textContent).toContain("A change applies at the next poll.");
  // No value is set here, so no Use default.
  expect(within(section()).queryByRole("button", { name: /Use default/ })).toBeNull();
});

test("a tab per repository, one repository's rows at a time", async () => {
  const batch = { ...SAMPLES.batch, state: "working" as const, repos: ["acme/api", "acme/demo"] };
  await openRepositories(seeded({ batch }));
  const tabs = [...section().querySelectorAll<HTMLElement>("[data-repo-tab]")];

  expect(tabs.map((tab) => [tab.dataset["repoTab"], tab.getAttribute("aria-selected")])).toEqual([
    ["acme/api", "true"],
    ["acme/demo", "false"],
  ]);
  expect([...section().querySelectorAll<HTMLElement>("[data-repo]")].map((row) => row.dataset["repo"])).toEqual(["acme/api"]);

  await userEvent.click(section().querySelector<HTMLElement>('[data-repo-tab="acme/demo"]')!);

  expect([...section().querySelectorAll<HTMLElement>("[data-repo]")].map((row) => row.dataset["repo"])).toEqual(["acme/demo"]);
  expect(rowOf("acme/demo").querySelectorAll("[role=radiogroup][data-setting]")).toHaveLength(2);
});

test("the_floor_and_ceiling_rows_show_their_steps_by_label", async () => {
  await openRepositories();
  await openModels();
  const steps = ["haiku, medium", "sonnet, medium", "sonnet, high", "opus, medium", "opus, high"];

  expect(optionsOf("acme/demo", "workerFloor")).toEqual(steps);
  expect(optionsOf("acme/demo", "workerCeiling")).toEqual([...steps, "fable, high"]);
  expect(checked("acme/demo", "workerCeiling")).toBe("opus, high");
  expect(hintOf("acme/demo", "Highest model")).toContain("No Worker runs above this without your Yes on its card.");
});

test("the_ceiling_row_states_the_c4_billing_risk", async () => {
  await openRepositories();
  await openModels();
  const risk = "A fable call can bill usage credits without asking, on plans where fable usage does.";
  expect(hintOf("acme/demo", "Highest model")).not.toContain(risk);

  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "fable, high" }));

  expect(hintOf("acme/demo", "Highest model")).toContain(risk);
});

test("a_floor_above_the_ceiling_blocks_apply", async () => {
  // Spec §8.5: Settings refuses to Apply such a pair.
  const app = await openRepositories();
  await openModels();
  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "sonnet, high" }));
  await userEvent.click(within(settingOf("acme/demo", "workerFloor")).getByRole("radio", { name: "opus, medium" }));

  const bounds = section().querySelector<HTMLElement>("[data-part=bounds]")!;
  expect(bounds.textContent).toBe("The floor is above the ceiling: Apply waits until the floor is at or below the ceiling.");
  expect(bounds.dataset["refused"]).toBe("true");
  await apply();
  await waitFor(() => expect(bar()?.querySelector("[data-part=reason]")?.textContent).toContain("the floor is above the ceiling"));
  expect(sentDocs(app)).toEqual([]);
});

test("a pair already crossed in the store says the ceiling wins, and a floor put under it applies", async () => {
  const app = mountApp({ fixture: withRepoDocs(repoDoc({ workerFloor: "c3/high", workerCeiling: "c2/high" })) });
  await waitFor(() => expect(screen.getByTestId("settings")).toBeTruthy());
  await openSettings("repositories");
  await waitFor(() => expect(section()).toBeTruthy());
  await openModels();

  expect(section().querySelector("[data-part=bounds]")?.textContent).toBe("The floor is above the ceiling: the ceiling wins, so a Worker starts at sonnet, high.");
  await userEvent.click(within(settingOf("acme/demo", "workerFloor")).getByRole("radio", { name: "sonnet, medium" }));
  await apply();
  await waitFor(() => expect(sentDocs(app).at(-1)).toMatchObject({ workerFloor: "c2/medium", workerCeiling: "c2/high" }));
});

test("a_remote_tab_offers_no_higher_ceiling", async () => {
  mountApp({ fixture: withRepoDocs(repoDoc({ workerCeiling: "c2/high" })), role: "remote" });
  await waitFor(() => expect(screen.getByTestId("settings")).toBeTruthy());
  await openSettings("repositories");
  await waitFor(() => expect(section()).toBeTruthy());
  await openModels();

  expect(optionsOf("acme/demo", "workerCeiling")).toEqual(["haiku, medium", "sonnet, medium", "sonnet, high"]);
  // The default c3/high is above the ceiling now: no Use default from here.
  expect(within(rowOf("acme/demo")).queryByRole("button", { name: "Use default for Highest model" })).toBeNull();
});

test("a choice is staged: gold with STAGED · was, nothing sent until Apply, which sends one doc", async () => {
  const app = await openRepositories();
  await openModels();
  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "sonnet, high" }));
  await userEvent.click(within(settingOf("acme/demo", "workerFloor")).getByRole("radio", { name: "sonnet, medium" }));

  expect(markOf("acme/demo", "Highest model")).toBe("STAGED · was default (opus, high)");
  expect(checked("acme/demo", "workerCeiling")).toBe("sonnet, high");
  expect(sentDocs(app)).toEqual([]);

  await apply();

  await waitFor(() => expect(sourceOf("acme/demo", "workerCeiling")).toBe("set here"));
  expect(sentDocs(app).map(({ kind, repo, workerFloor, workerCeiling }) => ({ kind, repo, workerFloor, workerCeiling }))).toEqual([
    { kind: "repoSettings", repo: "acme/demo", workerFloor: "c2/medium", workerCeiling: "c2/high" },
  ]);
  expect(sourceOf("acme/demo", "workerFloor")).toBe("set here");
  expect(markOf("acme/demo", "Highest model")).toBe("set here · default: opus, high");
});

test("choosing the default's value back on a rule at its default removes the change", async () => {
  await openRepositories();
  await openModels();
  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "sonnet, high" }));

  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "opus, high" }));

  expect(sourceOf("acme/demo", "workerCeiling")).toBe("default");
  expect(bar()).toBeNull();
});

test("Use default stages none: the doc drops the key and keeps the rest", async () => {
  const app = await openRepositories();
  await openModels();
  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "sonnet, high" }));
  await userEvent.click(within(settingOf("acme/demo", "workerFloor")).getByRole("radio", { name: "sonnet, medium" }));
  await apply();
  await waitFor(() => expect(sourceOf("acme/demo", "workerCeiling")).toBe("set here"));

  await userEvent.click(within(rowOf("acme/demo")).getByRole("button", { name: "Use default for Highest model" }));

  expect(markOf("acme/demo", "Highest model")).toBe("STAGED · was sonnet, high");
  expect(checked("acme/demo", "workerCeiling")).toBe("opus, high");
  expect(sentDocs(app)).toHaveLength(1);
  await apply();
  await waitFor(() => expect(sourceOf("acme/demo", "workerCeiling")).toBe("default"));
  const last = sentDocs(app).at(-1)!;
  expect(last).not.toHaveProperty("workerCeiling");
  expect(last.workerFloor).toBe("c2/medium");
});

test("a refused write fails the bar with its reason and keeps the choice staged", async () => {
  const app = await openRepositories();
  await openModels();
  await userEvent.click(within(settingOf("acme/demo", "workerCeiling")).getByRole("radio", { name: "sonnet, high" }));
  app.transport.rejectNext(new Error("the engine stopped"));

  await apply();

  await waitFor(() => expect(bar()?.querySelector("[data-part=reason]")?.textContent).toBe("Not applied: Highest model: the engine stopped."));
  expect(checked("acme/demo", "workerCeiling")).toBe("sonnet, high");
  expect(sourceOf("acme/demo", "workerCeiling")).toBeNull();
  expect(sentDocs(app)).toHaveLength(1);
});

test("with no repository the section says so", async () => {
  mountApp({ fixture: seeded({ batch: null }) });
  await waitFor(() => expect(screen.getByTestId("settings")).toBeTruthy());
  await openSettings("repositories");
  expect(section().textContent).toContain("No repository yet: a batch's repositories and the ones you connect show here.");
  expect(section().textContent).not.toContain("next poll");
  expect(section().querySelectorAll("[data-repo]")).toHaveLength(0);
  expect(section().querySelector("[role=tablist]")).toBeNull();
});

test("a repository's tab with staged rules says how many", async () => {
  await openRepositories();
  await openModels();
  const tab = () => document.querySelector<HTMLElement>('[data-repo-tab="acme/demo"]')!;
  expect(tab().textContent).toBe("acme/demo");

  await userEvent.click(within(settingOf("acme/demo", "workerFloor")).getByRole("radio", { name: "sonnet, medium" }));

  expect(tab().textContent).toBe("acme/demo · 1 staged");
});
