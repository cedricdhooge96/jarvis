import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import type { HostView } from "../../protocol/generated/HostView";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { MachineTie } from "../../protocol/generated/MachineTie";
import type { Request } from "../../protocol/generated/Request";
import { LOCAL_HOST } from "../../transport/localHost";
import { mountApp, openSettings, SAMPLES, seeded, unmountAll, type Mounted } from "../test-support";

afterEach(unmountAll);

const REPO = "acme/site";
const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const panel = () => section().querySelector<HTMLElement>("[role=tabpanel][data-repo-page=machines]")!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

const WSL: HostView = { ...LOCAL_HOST, name: "Ubuntu", kind: { type: "wsl", distro: "Ubuntu" } };
const BUILD_BOX: HostView = { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" } };

const setupDocs = (app: Mounted) =>
  app.transport.sent.flatMap((request: Request) => (request.type === "inbox.add" && request.doc.kind === "repoSetup" ? [request.doc as Extract<InboxDoc, { kind: "repoSetup" }>] : []));

/** A taken `repoSetup` doc of acme/site that ties it to `tie`. */
const tiedBy = (tie: MachineTie): InboxEntry =>
  ({
    id: "1795000000000-repoSetup-site",
    kind: "repoSetup",
    repo: REPO,
    rows: { install: null, checks: null, parts: null, devServer: null, filesToCopy: null, prTemplate: null, reviewers: null, board: null, permissionMode: null, allowList: null, machines: tie },
    at: "2026-11-18T09:30:00.000Z",
    doneAt: "2026-11-18T09:30:00.000Z",
    note: null,
  }) as InboxEntry;

async function openMachines({ inbox = [] as InboxEntry[], role = "desktop" as "desktop" | "remote" } = {}): Promise<Mounted> {
  const app = mountApp({
    fixture: seeded({
      batch: { ...SAMPLES.batch, state: "working", repos: [REPO] },
      repos: { [REPO]: { state: "confirmed", connectedAt: "2026-11-18T09:00:00.000Z", proposal: null } },
      inbox,
    }),
    role,
  });
  app.transport.setHosts([LOCAL_HOST, WSL, BUILD_BOX]);
  await openSettings("repositories");
  await waitFor(() => expect(section().querySelector("[data-repo-page=setup]")).toBeTruthy());
  await userEvent.click(within(section()).getByRole("tab", { name: "Machines" }));
  return app;
}

describe("Settings › Repositories › Machines (D10, P5-R5)", () => {
  test("the_machines_tab_edits_the_tie_and_waits_for_apply", async () => {
    const app = await openMachines();
    const tab = within(section()).getByRole("tab", { name: "Machines" });
    expect([tab.getAttribute("aria-selected"), tab.hasAttribute("disabled")]).toEqual(["true", false]);
    const mode = within(panel()).getByRole("radiogroup", { name: "Machines" });
    expect(within(mode).getByRole("radio", { name: /All machines/ }).getAttribute("aria-checked")).toBe("true");
    expect(panel().textContent).toContain("every ticked machine, in the order of Settings › Machines");
    // An order starts from today's: every ticked machine in the machines' order.
    await userEvent.click(within(mode).getByRole("radio", { name: /These machines, in order/ }));
    const names = () => [...panel().querySelectorAll<HTMLElement>("[data-tie-machine]")].map((each) => each.dataset["tieMachine"]);
    expect(names()).toEqual(["This machine", "Ubuntu", "build-box"]);
    await userEvent.click(within(panel()).getByRole("button", { name: "Move build-box up" }));
    await userEvent.click(within(panel()).getByRole("button", { name: "Remove This machine" }));
    expect(names()).toEqual(["build-box", "Ubuntu"]);
    // Nothing went out: the change waits for Apply.
    expect(setupDocs(app)).toEqual([]);
    await apply();
    await waitFor(() => expect(setupDocs(app).at(-1)?.rows.machines).toEqual({ kind: "order", machines: ["build-box", "Ubuntu"] }));
  });

  test("a_tie_of_gone_machines_shows_their_names_with_remove", async () => {
    const app = await openMachines({ inbox: [tiedBy({ kind: "order", machines: ["old-box", "nas"] })] });
    const gone = (name: string) => panel().querySelector<HTMLElement>(`[data-tie-machine="${name}"]`)!;
    await waitFor(() => expect(gone("old-box").textContent).toContain("gone"));
    expect(gone("nas").textContent).toContain("gone");
    // Parity M4: the chip in board 0.1's capitals.
    expect(getComputedStyle(within(gone("nas")).getByText("gone")).textTransform).toBe("uppercase");
    // What the order holds back is the engine's hold (D10, P5-C6): the HUD words no rule of its own (review M1).
    expect(panel().textContent).not.toContain("its work waits");
    await userEvent.click(within(gone("old-box")).getByRole("button", { name: "Remove old-box" }));
    await apply();
    await waitFor(() => expect(setupDocs(app).at(-1)?.rows.machines).toEqual({ kind: "order", machines: ["nas"] }));
  });

  test("an empty order cannot be applied: Apply stays off with its reason (P5-C12, review I2)", async () => {
    const app = await openMachines({ inbox: [tiedBy({ kind: "order", machines: ["Ubuntu"] })] });
    await waitFor(() => expect(panel().querySelector('[data-tie-machine="Ubuntu"]')).toBeTruthy());
    await userEvent.click(within(panel()).getByRole("button", { name: "Remove Ubuntu" }));
    // The house rule for a refused value: its reason under the rows, and Apply sends nothing while it stands.
    await waitFor(() => expect(section().querySelector("[data-part=repo-reasons]")?.textContent).toBe("Pick at least one machine, or All"));
    await apply();
    expect(setupDocs(app)).toEqual([]);
  });

  test("the row's head says where the Tie comes from once: its chip, or STAGED (review P3)", async () => {
    await openMachines();
    const row = () => panel().querySelector<HTMLElement>("[role=group][aria-labelledby]")!;
    const parts = () => [...row().children].map((child) => (child as HTMLElement).dataset["part"]);
    // The chip sits on the head's line, before the control placed under it.
    expect(parts().indexOf("aside")).toBeLessThan(parts().indexOf("control"));
    expect(row().querySelector("[data-part=aside]")?.textContent).toBe("Default");
    await userEvent.click(within(panel()).getByRole("radio", { name: /These machines, in order/ }));
    await waitFor(() => expect(row().querySelector("[data-part=aside]")).toBeNull());
    expect(row().textContent).toContain("STAGED");
  });

  test("a remote tab reads the Tie and may not change it", async () => {
    await openMachines({ inbox: [tiedBy({ kind: "order", machines: ["Ubuntu"] })], role: "remote" });
    await waitFor(() => expect(panel().querySelector('[data-tie-machine="Ubuntu"]')).toBeTruthy());
    expect(within(panel()).queryByRole("radiogroup")).toBeNull();
    expect(within(panel()).queryAllByRole("button", { name: /Remove|Move/ })).toEqual([]);
    expect(panel().textContent).toContain("read only · set at the desktop");
  });
});
