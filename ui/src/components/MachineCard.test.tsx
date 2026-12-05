import { render, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { hostCard, machineCards, NO_PICKS } from "../model/machines";
import { LOCAL_HOST } from "../transport/localHost";
import { MachineCard } from "./MachineCard";
import { unmountAll } from "./test-support";

afterEach(unmountAll);

const UBUNTU = { distro: "Ubuntu-24.04", hasClaude: true, proposed: true };

function renderCard(index: number, candidates = [UBUNTU], hosts = [LOCAL_HOST]) {
  const ticks: boolean[] = [];
  const steps: number[] = [];
  const card = machineCards(hosts, candidates, NO_PICKS)[index]!;
  render(
    <ul>
      <MachineCard card={card} tools={null} onTick={(ticked) => ticks.push(ticked)} onAgentsAtOnce={(value) => steps.push(value)} />
    </ul>,
  );
  return {
    ticks,
    steps,
    root: document.querySelector<HTMLElement>(`[data-machine="${card.name}"]`)!,
  };
}

test("a ticked machine shows its tick, its place, its tools and agents at once", async () => {
  const { ticks, steps, root } = renderCard(0, []);
  const box = within(root).getByRole("checkbox", {
    name: "Agents may run on This machine",
  });
  expect((box as HTMLInputElement).checked).toBe(true);
  expect(root.textContent).toContain("agents may run here");
  // P5-R25: the machine's system, the engine's word.
  expect(root.textContent).toContain("· Linux");
  expect(root.querySelector("[data-tool=claude]")!.textContent).toContain("Claude Code 2.1.316signed in");
  expect(root.querySelector("[data-tool=gh]")!.textContent).toContain("GitHub 2.98.0signed in as @reviewer-a");
  await userEvent.click(within(root).getByRole("button", { name: "More agents on This machine" }));
  expect(steps).toEqual([3]);
  await userEvent.click(box);
  expect(ticks).toEqual([false]);
});

test("a_proposed_wsl_card_is_ticked_and_says_claude_code_found_only", () => {
  const { root } = renderCard(1);
  expect((within(root).getByRole("checkbox") as HTMLInputElement).checked).toBe(true);
  // Parity M4: board 3.1's chip, mono capitals in cyan.
  const chip = within(root).getByText("Found by Jarvis");
  expect([getComputedStyle(chip).textTransform, getComputedStyle(chip).color]).toEqual(["uppercase", "rgb(79, 216, 255)"]);
  expect(root.querySelectorAll("li")).toHaveLength(1);
  // Parity M5: the same row look as a listed machine's (a ToolLine, found), not a mono capital label.
  expect(root.querySelector("[data-tool=claude][data-state=found]")?.textContent).toContain("Claude Codefound");
  expect(root.textContent).not.toContain("GitHub");
  expect(within(root).queryByRole("button", { name: /agents on/ })).toBeNull();
});

test("the_card_names_the_helper_before_the_tick", () => {
  const { root } = renderCard(1);
  expect(within(root).getByText("Jarvis puts its helper in Ubuntu-24.04 (one file in your home folder there). It installs nothing else.")).toBeTruthy();
});

test("an_unticked_card_says_nothing_is_installed_here", () => {
  const { root } = renderCard(0, [], [{ ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false } }]);
  expect((within(root).getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
  expect(within(root).getByText("Not ticked: nothing is installed here.")).toBeTruthy();
  expect(within(root).queryByRole("button", { name: /agents on/ })).toBeNull();
});

// Bounded resources (board 3.9, the maintainer's decision): under agents at once, builds at once (Auto, 1 … 8) and model
// calls at once (1 to 8), each sent at once.
test("a ticked machine's card steps builds at once from Auto and model calls at once", async () => {
  const host = { ...LOCAL_HOST, buildsAuto: 3, settings: { ...LOCAL_HOST.settings, buildsAtOnce: null, callsAtOnce: 4 } };
  const card = machineCards([host], [], NO_PICKS)[0]!;
  const builds: (number | null)[] = [];
  const calls: number[] = [];
  const { rerender } = render(
    <ul>
      <MachineCard card={card} tools={null} onTick={() => {}} onAgentsAtOnce={() => {}} onBuildsAtOnce={(value) => builds.push(value)} onCallsAtOnce={(value) => calls.push(value)} />
    </ul>,
  );
  const root = document.querySelector<HTMLElement>(`[data-machine="${card.name}"]`)!;
  const value = (name: string) => (within(root).getByRole("spinbutton", { name }) as HTMLInputElement).value;
  expect([value("builds at once"), value("model calls at once")]).toEqual(["Auto (3)", "4"]);
  expect(root.querySelector("[data-part=builds-hint]")!.textContent).toBe("Auto, 1 … 8");
  expect((within(root).getByRole("button", { name: "Fewer builds at once on This machine" }) as HTMLButtonElement).disabled).toBe(true);
  await userEvent.click(within(root).getByRole("button", { name: "More builds at once on This machine" }));
  await userEvent.click(within(root).getByRole("button", { name: "More model calls at once on This machine" }));
  expect([builds, calls]).toEqual([[1], [5]]);

  // At 1, − goes back to Auto.
  const one = machineCards([{ ...host, settings: { ...host.settings, buildsAtOnce: 1 } }], [], NO_PICKS)[0]!;
  rerender(
    <ul>
      <MachineCard card={one} tools={null} onTick={() => {}} onAgentsAtOnce={() => {}} onBuildsAtOnce={(value) => builds.push(value)} onCallsAtOnce={(value) => calls.push(value)} />
    </ul>,
  );
  expect(root.querySelector("[data-part=builds-hint]")!.textContent).toBe("at 1, − gives Auto (3)");
  await userEvent.click(within(root).getByRole("button", { name: "Fewer builds at once on This machine" }));
  expect(builds).toEqual([1, null]);
});

// Fix round 1 of bounded resources Task 14 (I2, board 3.9's DECIDED note): every machine shows its room line in
// Settings, ticked or not: beside the steppers of a ticked machine, on its own ruled row under an unticked one's lines.
test("in Settings every machine shows its room line, ticked or not, red under a floor with why", () => {
  const box = { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh" as const, alias: "build-box" }, room: { diskFreeGb: 8, memoryFreeTenthsGb: 52, low: "disk" as const, floorTenthsGb: 100 } };
  const here = { ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false }, room: { diskFreeGb: 310, memoryFreeTenthsGb: 64, low: null, floorTenthsGb: null } };
  render(
    <ul>
      <MachineCard card={hostCard(here, false, true, null, "settings")} tools={null} onTick={() => {}} onAgentsAtOnce={() => {}} onBuildsAtOnce={() => {}} onCallsAtOnce={() => {}} />
      <MachineCard card={hostCard(box, true, true, null, "settings")} tools={null} onTick={() => {}} onAgentsAtOnce={() => {}} onBuildsAtOnce={() => {}} onCallsAtOnce={() => {}} />
    </ul>,
  );
  const card = (name: string) => document.querySelector<HTMLElement>(`[data-machine="${name}"]`)!;

  // Unticked: no stepper; the room line on its own row under a rule, after the card's line.
  const unticked = card(LOCAL_HOST.name);
  expect(unticked.querySelector("[data-part=machine-columns]")).toBeNull();
  const ruled = unticked.querySelector<HTMLElement>("[data-part=room]")!;
  expect(ruled.textContent).toBe("Room310 GB free · 6.4 GB memory free");
  expect(getComputedStyle(ruled).borderTopWidth).toBe("1px");
  expect(unticked.querySelector("[data-part=room-note]")).toBeNull();

  // Ticked: the room line in the column beside the steppers, the disk red, the note under it with the engine's floor.
  const ticked = card("build-box");
  const columns = ticked.querySelector<HTMLElement>("[data-part=machine-columns]")!;
  const [steppers, room] = [...columns.children] as HTMLElement[];
  expect(within(steppers!).getAllByRole("spinbutton")).toHaveLength(3);
  expect(room!.querySelector("[data-part=room]")!.textContent).toBe("Room8 GB free · 5.2 GB memory free");
  expect(getComputedStyle(room!.querySelector("[data-part=room-disk]")!).color).toBe("rgb(255, 90, 102)");
  expect(room!.querySelector("[data-part=room-note]")!.textContent).toBe("Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. Running work goes on.");
});

test("the first launch's cards show no room line (board 3.1)", () => {
  const { root } = renderCard(0);
  expect(root.querySelector("[data-part=room]")).toBeNull();
});
