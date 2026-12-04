import { waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import type { HostView } from "../../protocol/generated/HostView";
import type { Item } from "../../protocol/generated/Item";
import type { Request } from "../../protocol/generated/Request";
import { clockTime } from "../../model/time";
import { LOCAL_HOST } from "../../transport/localHost";
import { FIXED_NOW, mountApp, openSettings, SAMPLES, seeded, settingsDialog as dialog, unmountAll } from "../test-support";

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

afterEach(async () => {
  unmountAll();
  await page.viewport(...VIEWPORT);
});

const HOUR = 60 * 60 * 1000;
const at = (offset: number) => new Date(FIXED_NOW + offset).toISOString();

/** Board 5.16's usage: the five hours at 64 %, resetting today; the week at 38 %, resetting in two days. */
const USAGE = {
  model: "Opus",
  modelId: "claude-opus",
  effort: null,
  fiveHour: { usedPercentage: 64, resetsAt: at(4 * HOUR) },
  sevenDay: { usedPercentage: 38, resetsAt: at(48 * HOUR) },
  at: at(-HOUR),
};

/** Two held Items of board 5.16: #31 of the batch, #108 loose. */
const HELD: Record<string, Item> = {
  "acme-demo-31": { ...SAMPLES.item, n: 31, title: "Cache the token", class: "todo", worker: null, pr: null },
  "acme-demo-108": { ...SAMPLES.item, n: 108, title: "Fix total rounding", class: "todo", worker: null, pr: null },
};

/** A batch with its usage read, and two Items held, #108 loose (in no batch). */
function seed() {
  const fixture = seeded({
    batch: { ...SAMPLES.batch, agent: USAGE },
    items: HELD,
    holds: [
      { item: "acme-demo-31", reason: "waits for a free agent place on Build box", wait: "agent" },
      { item: "acme-demo-108", reason: "usage above 95 %: starts wait", wait: "usage" },
    ],
  });
  delete fixture.hud.items["acme-demo-108"]!.batch;
  return fixture;
}

/** This machine with 2 agents at once, and `Build box` with 1 (board 5.16's two rows). */
const HOSTS: HostView[] = [LOCAL_HOST, { ...LOCAL_HOST, name: "Build box", kind: { type: "ssh", alias: "build-box" }, settings: { ...LOCAL_HOST.settings, agentsAtOnce: 1 } }];

const section = () => dialog().querySelector<HTMLElement>("[data-part=limits]")!;
const bar = () => dialog().querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
const machine = (name: string) => section().querySelector<HTMLElement>(`[data-machine="${name}"]`)!;
const rule = (name: string) => section().querySelector<HTMLElement>(`[data-rule="${name}"]`)!;
const rateRow = () => section().querySelector<HTMLElement>("[data-part=rate-ask]")!;
const chips = () => [...section().querySelectorAll("[data-rule] [data-part=source]")].map((chip) => chip.textContent);

function sent<T extends Request["type"]>(requests: readonly Request[], type: T): Extract<Request, { type: T }>[] {
  return requests.filter((request): request is Extract<Request, { type: T }> => request.type === type);
}

describe("Limits and usage (board 5.16)", () => {
  test("limits_shows_agents_at_once_per_machine", async () => {
    const app = mountApp({ fixture: seed() });
    app.transport.setHosts(HOSTS);
    await page.viewport(1440, 900);
    await openSettings("limits");

    // One row per machine, each its own number of agents at once.
    await waitFor(() => expect(machine("Build box")).toBeTruthy());
    expect(within(machine("This machine")).getByRole("spinbutton", { name: "Agents at once on This machine" })).toHaveProperty("value", "2");
    expect(within(machine("Build box")).getByRole("spinbutton", { name: "Agents at once on Build box" })).toHaveProperty("value", "1");
    // Issue #35: the machine's agents at once is the one limit; no note sends the user to a batch's own.
    expect(section().textContent).not.toContain("A batch has its own");

    // A change waits for Apply; Apply sends the whole list with Build box's new number.
    await userEvent.click(within(machine("Build box")).getByRole("button", { name: "More agents on Build box" }));
    expect(bar()).not.toBeNull();
    expect(sent(app.transport.sent, "hosts.set")).toHaveLength(0);
    await apply();
    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const [written] = sent(app.transport.sent, "hosts.set");
    expect(written?.hosts.map(({ name, settings }) => [name, settings.agentsAtOnce])).toEqual([
      ["This machine", 2],
      ["Build box", 2],
    ]);
    expect(within(machine("Build box")).getByRole("spinbutton", { name: "Agents at once on Build box" })).toHaveProperty("value", "2");
  });

  test("a remote tab reads each machine's agents at once and cannot change them (§10 rule 7)", async () => {
    const app = mountApp({ fixture: seed(), role: "remote" });
    app.transport.setHosts(HOSTS);
    await openSettings("limits");

    await waitFor(() => expect(machine("Build box")).toBeTruthy());
    // Its only button is help's About (issue #6), which reads.
    expect(within(machine("Build box")).queryAllByRole("button").map((button) => button.dataset["action"])).toEqual(["toggle-help"]);
    expect(machine("Build box").querySelector("[data-part=read-only-value]")?.textContent).toBe("1 agent at once");
  });

  test("a remote tab reads the usage rules, set at the desktop (Ruling R30)", async () => {
    mountApp({ fixture: seed(), role: "remote" });
    await openSettings("limits");

    expect(within(rule("askAbove")).queryByRole("switch")).toBeNull();
    expect(within(rule("askAbove")).queryByRole("textbox")).toBeNull();
    expect([...section().querySelectorAll("[data-rule] [data-part=read-only-value]")].map((value) => value.textContent)).toEqual(["on · 80 %", "on · 80 %", "on · 95 %"]);
    expect(rule("askAbove").textContent).toContain("read only · set at the desktop");
  });

  test("the_meters_show_percent_and_reset", async () => {
    mountApp({ fixture: seed() });
    await openSettings("limits");

    const five = within(section()).getByRole("meter", { name: "5 hours" });
    const week = within(section()).getByRole("meter", { name: "7 days" });
    expect([five.getAttribute("aria-valuenow"), five.textContent]).toEqual(["64", "5 hours64 %"]);
    expect([week.getAttribute("aria-valuenow"), week.textContent]).toEqual(["38", "7 days38 %"]);
    const weekday = new Date(FIXED_NOW + 48 * HOUR).toLocaleDateString("en-US", { weekday: "short" });
    expect([...section().querySelectorAll("[data-part=resets]")].map((line) => line.textContent)).toEqual([
      `resets today ${clockTime(at(4 * HOUR))}`,
      `resets ${weekday} ${clockTime(at(48 * HOUR))}`,
    ]);
  });

  test("the meters say unknown while the usage cannot be read (board 5.16 FAILS)", async () => {
    mountApp({ fixture: seeded({ items: HELD }) });
    await openSettings("limits");

    const five = within(section()).getByRole("meter", { name: "5 hours" });
    expect(five.getAttribute("aria-valuenow")).toBeNull();
    expect(five.getAttribute("aria-valuetext")).toBe("unknown");
    expect(five.textContent).toBe("5 hoursunknown");
    // Board 5.16 FAILS: the line under it says the rules hold nothing.
    expect(section().querySelector("[data-part=resets]")?.textContent).toBe("The usage cannot be read: the rules hold nothing.");
  });

  test("a_rule_can_be_turned_off_and_its_threshold_set", async () => {
    const app = mountApp({ fixture: seed() });
    await openSettings("limits");

    // The three rules on at their defaults, each with its DEFAULT chip (issue #96: the new-work rule between them).
    expect(rule("askAbove").textContent).toContain("Ask me before a start when the week is above");
    expect(within(rule("askAbove")).getByRole("switch", { name: "Ask before a start" }).getAttribute("aria-checked")).toBe("true");
    expect(within(rule("askAbove")).getByRole("textbox", { name: "Ask before a start above, in percent" })).toHaveProperty("value", "80");
    expect(within(rule("holdAbove")).getByRole("textbox", { name: "Hold all starts above, in percent" })).toHaveProperty("value", "95");
    expect(within(rule("holdNewAbove")).getByRole("textbox", { name: "Hold new Items above, in percent" })).toHaveProperty("value", "80");
    expect(chips()).toEqual(["Default", "Default", "Default"]);

    // Off: the ask rule; set: the hold rule to 90. A threshold out of range is refused before Apply.
    await userEvent.click(within(rule("askAbove")).getByRole("switch"));
    const hold = within(rule("holdAbove")).getByRole("textbox", { name: "Hold all starts above, in percent" });
    await userEvent.clear(hold);
    await userEvent.type(hold, "120");
    expect(rule("holdAbove").textContent).toContain("A whole number from 1 to 100.");
    // An out-of-range threshold holds the Apply back: nothing is sent.
    await apply();
    expect(sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings")).toEqual([]);
    await userEvent.clear(hold);
    await userEvent.type(hold, "90");
    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("2 changes applied"));
    const docs = sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings");
    expect(docs.map((request) => request.doc)).toEqual([{ kind: "settings", usageRules: { askAbove: null, holdAbove: 90, holdNewAbove: 80 }, at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null }]);
    // What holds now: the ask rule off, the hold rule set here; the ask rule's threshold stays its default.
    expect(within(rule("askAbove")).getByRole("switch").getAttribute("aria-checked")).toBe("false");
    expect(chips()).toEqual(["Set here", "Default", "Set here"]);
  });

  // D17 U6 A: on a phone a rule row is two lines: its name with the DEFAULT or SET HERE chip at its right, then the
  // switch and the number on one line.
  // Issue #60: the section uses the width: its parts two a line on an ultra-wide window, never more, one under another
  // at 1440 and on a phone (the maintainer, 2026-12-02: "Preferably 1 card horizontally, max 2").
  test("its parts sit two a line at 3440, one under another at 1440 and on a phone", async () => {
    mountApp({ fixture: seed() });
    const parts = () => ["agents-at-once", "usage", "usage-rules", "holds-now"].map((part) => section().querySelector<HTMLElement>(`[data-part=${part}]`)!.getBoundingClientRect());
    const lines = () => new Set(parts().map((part) => Math.round(part.top))).size;
    await page.viewport(1440, 900);
    await openSettings("limits");
    expect(lines()).toBe(4);
    await page.viewport(3440, 1440);
    expect(lines()).toBe(2);
    // Bounded resources: builds and model calls at once sit under agents at once, in the same part.
    const [agents, places] = ["agents-at-once", "places-at-once"].map((part) => section().querySelector<HTMLElement>(`[data-part=${part}]`)!.getBoundingClientRect());
    expect([Math.round(places!.left), places!.top > agents!.bottom]).toEqual([Math.round(agents!.left), true]);
    await page.viewport(390, 844);
    expect(lines()).toBe(4);
  });

  test("on a phone a rule row puts its chip beside its name and the switch beside its number", async () => {
    await page.viewport(390, 844);
    mountApp({ fixture: seed() });
    await openSettings("limits");
    const row = rule("askAbove");
    const box = (element: Element) => element.getBoundingClientRect();
    const name = row.querySelector("[data-part=label]")!;
    const chip = row.querySelector("[data-part=source]")!;
    const toggle = within(row).getByRole("switch");
    const field = within(row).getByRole("textbox");
    const middle = (element: Element) => box(element).top + box(element).height / 2;
    expect(Math.abs(middle(chip) - middle(name)), "the chip on the name's line").toBeLessThan(box(name).height);
    expect(box(chip).left, "the chip right of the name").toBeGreaterThan(box(name).left);
    expect(Math.abs(middle(toggle) - middle(field)), "the switch and the number on one line").toBeLessThan(8);
    expect(box(toggle).top, "the controls under the name").toBeGreaterThanOrEqual(box(name).bottom);
  });

  test("a rule that is off has no threshold to type, and turning it off drops a typed one", async () => {
    mountApp({ fixture: seed() });
    await openSettings("limits");
    const field = () => within(rule("askAbove")).getByRole("textbox", { name: "Ask before a start above, in percent" }) as HTMLInputElement;

    await userEvent.clear(field());
    await userEvent.type(field(), "70");
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
    await userEvent.click(within(rule("askAbove")).getByRole("switch"));
    // Off: the field is disabled at the default, and only the switch waits for Apply.
    expect(field().disabled).toBe(true);
    expect(field().value).toBe("80");
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
  });

  // Spec §5.4 ("the number is a setting"), final fix wave I2: the rate card's threshold, a row as the usage rules'.
  test("the rate card's threshold is a rule row: Ask before rating more than [10] Items, 1 to 999, Apply sends it", async () => {
    const app = mountApp({ fixture: seed() });
    await openSettings("limits");
    const field = () => within(rateRow()).getByRole("textbox", { name: "Ask before rating more than, in Items" });

    expect(rateRow().textContent).toContain("Ask before rating more than");
    expect(rateRow().textContent).toContain("Items");
    expect(field()).toHaveProperty("value", "10");
    expect(rateRow().querySelector("[data-part=source]")?.textContent).toBe("Default");

    await userEvent.clear(field());
    await userEvent.type(field(), "1000");
    expect(rateRow().textContent).toContain("A whole number from 1 to 999.");
    await apply();
    expect(sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings")).toEqual([]);
    await userEvent.clear(field());
    await userEvent.type(field(), "25");
    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const docs = sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings");
    // A whole layer: the rules that hold ride with it.
    expect(docs.map((request) => request.doc)).toEqual([{ kind: "settings", usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 25, at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null }]);
    expect(rateRow().querySelector("[data-part=source]")?.textContent).toBe("Set here");
    expect(field()).toHaveProperty("value", "25");
  });

  // Issue #13: the rating Questions at once, a row as the rate card's threshold's, in the same whole-layer doc.
  test("the rating questions at once are a rule row: Rating questions at once [4] per batch, 1 to 20, Apply sends it", async () => {
    const app = mountApp({ fixture: seed() });
    await openSettings("limits");
    const row = () => section().querySelector<HTMLElement>("[data-part=questions-at-once]")!;
    const field = () => within(row()).getByRole("textbox", { name: "Rating questions at once, per batch" });
    expect(row().textContent).toContain("per batch");
    expect(field()).toHaveProperty("value", "4");
    expect(row().querySelector("[data-part=source]")?.textContent).toBe("Default");

    await userEvent.clear(field());
    await userEvent.type(field(), "21");
    expect(row().textContent).toContain("A whole number from 1 to 20.");
    await userEvent.clear(field());
    await userEvent.type(field(), "3");
    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const docs = sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings");
    expect(docs.map((request) => request.doc)).toEqual([{ kind: "settings", usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, questionsAtOnce: 3, at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null }]);
    expect(row().querySelector("[data-part=source]")?.textContent).toBe("Set here");
  });

  // Issue #114: one switch keeps every worktree after a merge, so no clean-up card asks; off by default. On no board.
  test("keep worktrees after merge is a switch, off by default; Apply sends it in the settings doc", async () => {
    const app = mountApp({ fixture: seed() });
    await openSettings("limits");
    const row = () => section().querySelector<HTMLElement>("[data-part=keep-worktrees]")!;
    const toggle = () => within(row()).getByRole("switch", { name: "Keep worktrees after merge" });
    expect(row().textContent).toContain("Keep worktrees after merge");
    expect(toggle().getAttribute("aria-checked")).toBe("false");
    expect(row().querySelector("[data-part=source]")?.textContent).toBe("Default");

    await userEvent.click(toggle());
    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const docs = sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings");
    expect(docs.map((request) => request.doc)).toEqual([{ kind: "settings", usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, keepWorktrees: true, at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null }]);
    expect(toggle().getAttribute("aria-checked")).toBe("true");
    expect(row().querySelector("[data-part=source]")?.textContent).toBe("Set here");
  });

  // Issue #107: one switch lets the agent tool's own hooks (a plugin's commit review on a fixed top model) run in the
  // sessions Jarvis starts; off by default, so no hook spends outside the limits. On no board.
  test("agent tool hooks in Jarvis sessions is a switch, off by default; Apply sends it in the settings doc", async () => {
    const app = mountApp({ fixture: seed() });
    await openSettings("limits");
    const row = () => section().querySelector<HTMLElement>("[data-part=agent-hooks]")!;
    const toggle = () => within(row()).getByRole("switch", { name: "Agent tool hooks in Jarvis sessions" });
    expect(row().textContent).toContain("Agent tool hooks in Jarvis sessions");
    expect(toggle().getAttribute("aria-checked")).toBe("false");
    expect(row().querySelector("[data-part=source]")?.textContent).toBe("Default");

    await userEvent.click(toggle());
    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const docs = sent(app.transport.sent, "inbox.add").filter((request) => request.doc.kind === "settings");
    expect(docs.map((request) => request.doc)).toEqual([{ kind: "settings", usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, agentHooks: true, at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null }]);
    expect(toggle().getAttribute("aria-checked")).toBe("true");
    expect(row().querySelector("[data-part=source]")?.textContent).toBe("Set here");
  });

  test("a remote tab reads agent tool hooks in Jarvis sessions, set at the desktop", async () => {
    const fixture = seed();
    fixture.inbox = [{ id: "1793354400000-settings-a1", kind: "settings", agentHooks: true, at: "2026-11-10T08:00:00.000Z", doneAt: "2026-11-10T08:00:00.000Z", note: null }];
    mountApp({ fixture, role: "remote" });
    await openSettings("limits");
    const row = section().querySelector<HTMLElement>("[data-part=agent-hooks]")!;

    expect(within(row).queryByRole("switch")).toBeNull();
    expect(row.querySelector("[data-part=read-only-value]")?.textContent).toBe("on");
    expect(row.textContent).toContain("read only · set at the desktop");
  });

  test("a remote tab reads keep worktrees after merge, set at the desktop", async () => {
    const fixture = seed();
    fixture.inbox = [{ id: "1793354400000-settings-a1", kind: "settings", keepWorktrees: true, at: "2026-11-10T08:00:00.000Z", doneAt: "2026-11-10T08:00:00.000Z", note: null }];
    mountApp({ fixture, role: "remote" });
    await openSettings("limits");
    const row = section().querySelector<HTMLElement>("[data-part=keep-worktrees]")!;

    expect(within(row).queryByRole("switch")).toBeNull();
    expect(row.querySelector("[data-part=read-only-value]")?.textContent).toBe("on");
    expect(row.textContent).toContain("read only · set at the desktop");
  });

  // D17 U6 A: on a phone the row is the usage rules' shape: its name with the chip at its right, the number under it.
  test("on a phone the rate card's threshold puts its chip beside its name", async () => {
    await page.viewport(390, 844);
    mountApp({ fixture: seed() });
    await openSettings("limits");
    const box = (element: Element) => element.getBoundingClientRect();
    const name = rateRow().querySelector("[data-part=label]")!;
    const chip = rateRow().querySelector("[data-part=source]")!;
    const field = within(rateRow()).getByRole("textbox");
    const middle = (element: Element) => box(element).top + box(element).height / 2;
    expect(Math.abs(middle(chip) - middle(name)), "the chip on the name's line").toBeLessThan(box(name).height);
    expect(box(chip).left, "the chip right of the name").toBeGreaterThan(box(name).left);
    expect(box(field).top, "the number under the name").toBeGreaterThanOrEqual(box(name).bottom);
  });

  test("a remote tab reads the rate card's threshold, set at the desktop (Ruling R30)", async () => {
    const fixture = seed();
    fixture.inbox = [{ id: "1793354400000-settings-a1", kind: "settings", usageRules: { askAbove: 80, holdAbove: 95, holdNewAbove: 80 }, rateAskAbove: 25, at: "2026-11-10T08:00:00.000Z", doneAt: "2026-11-10T08:00:00.000Z", note: null }];
    mountApp({ fixture, role: "remote" });
    await openSettings("limits");

    expect(within(rateRow()).queryByRole("textbox")).toBeNull();
    expect(rateRow().querySelector("[data-part=read-only-value]")?.textContent).toBe("25 Items");
    expect(rateRow().textContent).toContain("Ask before rating more than");
    expect(rateRow().textContent).toContain("read only · set at the desktop");
  });

  test("what_holds_work_now_lists_each_item", async () => {
    mountApp({ fixture: seed() });
    await openSettings("limits");

    const holds = section().querySelector<HTMLElement>("[data-part=holds-now]")!;
    expect(holds.querySelector("[data-part=holds-count]")?.textContent).toBe("2 Items");
    const rows = [...holds.querySelectorAll<HTMLElement>("[data-hold]")];
    expect(rows.map((row) => row.dataset["hold"])).toEqual(["acme-demo-31", "acme-demo-108"]);
    expect(rows.map((row) => [row.querySelector("[data-part=hold-title]")?.textContent, row.querySelector("[data-part=hold-batch]")?.textContent, row.querySelector("[data-part=hold-reason]")?.textContent])).toEqual([
      ["#31 Cache the token", "My iteration", "NO FREE MACHINE"],
      ["#108 Fix total rounding", "loose", "USAGE"],
    ]);
    // Task 17 M1: the word is the board's; the engine's sentence goes with it.
    expect(rows[1]!.querySelector("[data-part=hold-reason]")?.getAttribute("data-reason")).toBe("usage above 95 %: starts wait");
    // Each held Item's cell: HELD, and its number.
    expect(rows[0]!.querySelector(".cell")?.getAttribute("data-word")).toBe("HELD");
    expect(rows[0]!.querySelector("[role=img]")?.getAttribute("aria-label")).toBe("HELD cell #31");
  });

  test("a held Item whose clone failed offers Try again on that machine (P5-R39)", async () => {
    const line = "clone failed on This machine: Repository not found";
    const app = mountApp({
      fixture: seeded({
        items: { "acme-demo-31": { ...HELD["acme-demo-31"]!, next: line } },
        repos: { "acme/demo": { state: "confirmed", proposal: null, connectedAt: at(-HOUR) } },
        holds: [{ item: "acme-demo-31", reason: line, wait: "cloneFailed" }],
      }),
    });
    app.transport.setRepoFacts({ "acme/demo": { access: "write", clones: [{ host: "This machine", state: { kind: "failed", reason: "Repository not found" } }] } });
    await openSettings("limits");

    const row = await waitFor(() => section().querySelector<HTMLElement>('[data-hold="acme-demo-31"]')!);
    expect(row.querySelector("[data-part=hold-reason]")?.textContent).toBe("CLONE FAILED");
    await userEvent.click(await within(row).findByRole("button", { name: "Try again on This machine" }));
    await waitFor(() => expect(app.transport.sent.some((request) => request.type === "repo.clone" && request.host === "This machine")).toBe(true));
  });

  // Bounded resources, board 0.1's rows (the maintainer's decision (a)): under the title the Item's own line, and the
  // board's word for a machine whose free disk or memory is under the floor.
  test("a held Item shows its line under its title, DISK FULL and LOW MEMORY for its machine's room", async () => {
    mountApp({
      fixture: seeded({
        items: HELD,
        holds: [
          { item: "acme-demo-31", reason: "waits for free disk on build-box", wait: "disk" },
          { item: "acme-demo-108", reason: "waits for free memory on This machine", wait: "memory" },
        ],
      }),
    });
    await openSettings("limits");

    const rows = [...section().querySelectorAll<HTMLElement>("[data-part=holds-now] [data-hold]")];
    expect(rows.map((row) => [row.querySelector("[data-part=hold-line]")?.textContent, row.querySelector("[data-part=hold-reason]")?.textContent])).toEqual([
      ["waits for free disk on build-box", "DISK FULL"],
      ["waits for free memory on This machine", "LOW MEMORY"],
    ]);
  });

  // Bounded resources, board 0.1's rows: every build or model place of the Item's machine is in use.
  test("a held Item waiting for a place shows BUILD PLACE or MODEL PLACE under its line", async () => {
    mountApp({
      fixture: seeded({
        items: HELD,
        holds: [
          { item: "acme-demo-31", reason: "waits for a build place on build-box", wait: "buildPlace" },
          { item: "acme-demo-108", reason: "waits for a model place on This machine", wait: "callPlace" },
        ],
      }),
    });
    await openSettings("limits");

    const rows = [...section().querySelectorAll<HTMLElement>("[data-part=holds-now] [data-hold]")];
    expect(rows.map((row) => [row.querySelector("[data-part=hold-line]")?.textContent, row.querySelector("[data-part=hold-reason]")?.textContent])).toEqual([
      ["waits for a build place on build-box", "BUILD PLACE"],
      ["waits for a model place on This machine", "MODEL PLACE"],
    ]);
  });

  // Bounded resources (board 5.16, the maintainer's decision): a row per machine with builds at once (Auto, 1 … 8) and
  // model calls at once (1 to 8); each change waits for Apply, which sends them in one hosts.set.
  test("builds and model calls at once per machine: Auto shows its number, and Apply sends hosts.set", async () => {
    const app = mountApp({ fixture: seed() });
    app.transport.setHosts([{ ...HOSTS[0]!, buildsAuto: 3 }, { ...HOSTS[1]!, settings: { ...HOSTS[1]!.settings, buildsAtOnce: 1, callsAtOnce: 4 } }]);
    await page.viewport(1440, 900);
    await openSettings("limits");

    const places = (name: string) => section().querySelector<HTMLElement>(`[data-part=places-at-once] [data-places="${name}"]`)!;
    await waitFor(() => expect(places("Build box")).toBeTruthy());
    const value = (name: string, limit: string) => (within(places(name)).getByRole("spinbutton", { name: limit }) as HTMLInputElement).value;
    expect([value("This machine", "builds at once"), value("This machine", "model calls at once")]).toEqual(["Auto (3)", "4"]);
    expect([value("Build box", "builds at once"), value("Build box", "model calls at once")]).toEqual(["1", "4"]);
    expect(section().querySelector("[data-part=places-note]")?.textContent).toBe(
      "Builds at once: Auto, 1 … 8. Auto shows its number (memory ÷ 4 GB). At 1, − goes back to Auto. Model calls at once: 1 to 8.",
    );

    // At 1, − goes back to Auto; each change waits for Apply.
    await userEvent.click(within(places("Build box")).getByRole("button", { name: "Fewer builds at once on Build box" }));
    await userEvent.click(within(places("This machine")).getByRole("button", { name: "More model calls at once on This machine" }));
    expect(value("Build box", "builds at once")).toBe("Auto (2)");
    expect(sent(app.transport.sent, "hosts.set")).toHaveLength(0);
    await apply();
    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("2 changes applied"));
    const [written] = sent(app.transport.sent, "hosts.set");
    expect(written?.hosts.map(({ name, settings }) => [name, settings.buildsAtOnce, settings.callsAtOnce])).toEqual([
      ["This machine", null, 5],
      ["Build box", null, 4],
    ]);
  });

  test("a remote tab reads each machine's builds and model calls at once", async () => {
    const app = mountApp({ fixture: seed(), role: "remote" });
    app.transport.setHosts([{ ...HOSTS[0]!, buildsAuto: 3 }]);
    await openSettings("limits");

    const row = await waitFor(() => section().querySelector<HTMLElement>("[data-part=places-at-once] [data-places]")!);
    expect(within(row).queryByRole("spinbutton")).toBeNull();
    expect(row.querySelector("[data-part=read-only-value]")?.textContent).toBe("Auto (3) builds at once · 4 model calls at once");
  });

  test("nothing held reads so", async () => {
    mountApp({ fixture: seeded({ items: HELD }) });
    await openSettings("limits");

    expect(section().querySelector("[data-part=holds-now]")?.textContent).toContain("Nothing holds work now.");
  });
});

// The Apply bar's own rules, on a repository's rule since protocol 9: the Lowest model since user-flow P4 moved the five
// rules into the flows.
describe("the Apply bar on a repository's rule", () => {
  /** The base store: item 101 with its open choice question. */
  const SEED = seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice } });
  const floor = () => dialog().querySelector<HTMLElement>("[data-setting=workerFloor]")!;
  /** Raises acme/demo's Lowest model one step, on its Models tab. */
  const rebase = async () => {
    await userEvent.click(within(dialog()).getByRole("tab", { name: "Models" }));
    await userEvent.click(within(floor()).getByRole("radio", { name: "sonnet, medium" }));
  };
  const sentRepoSettings = (requests: readonly Request[]) => requests.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "repoSettings" ? [request] : []));

  test("Apply writes one repoSettings doc, the bar says applied, and the HUD says so", async () => {
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await rebase();

    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const [written] = sentRepoSettings(app.transport.sent);
    expect(sentRepoSettings(app.transport.sent)).toHaveLength(1);
    expect(written?.id).toMatch(new RegExp(`^${FIXED_NOW}-repoSettings-[0-9a-z]+$`));
    expect(written?.doc).toEqual({ kind: "repoSettings", repo: "acme/demo", workerFloor: "c2/medium", at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null });
    expect(dialog().querySelector("[data-source-of=workerFloor]")?.textContent).toBe("set here");
    expect(dialog().open).toBe(true);
    await waitFor(() => expect(app.playerFake.said).toContainEqual([{ key: "answer-sent", text: "Noted, sir." }]));
  });

  test("a send that throws fails the bar with why, and keeps the change", async () => {
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await rebase();
    app.transport.rejectNext(new Error("the engine stopped"));

    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=reason]")?.textContent).toBe("Not applied: Lowest model: the engine stopped."));
    expect(bar()!.querySelector("[data-part=heading]")!.textContent).toBe("Not applied");
    expect(bar()!.querySelector("[data-action=apply-settings]")!.textContent).toBe("Try again");
    expect(within(floor()).getByRole("radio", { name: "sonnet, medium" }).getAttribute("aria-checked")).toBe("true");
  });
});
