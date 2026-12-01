import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { RemoteChange } from "../protocol/generated/RemoteChange";
import type { Request } from "../protocol/generated/Request";
import { GATEWAY_OFF } from "../transport/fixture";
import { mountApp, seeded, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const PHONE: DeviceView = { id: "00000000000000c3", name: "Chrome on Android", pairedBy: "code", pairedAt: "2026-10-30T09:00:00Z", lastSeenAt: "2026-10-30T09:59:00Z", connected: true };
const CHECKS: RemoteChange = {
  doc: "1796000000000-repoSetup-r",
  device: PHONE.id,
  name: PHONE.name,
  repo: "acme/demo",
  at: "2026-10-30T09:58:00.000Z",
  rows: ["checks"],
  flows: [],
  highestModel: false,
  always: null,
  what: "Checks",
  open: true,
  undo: null,
};
const CHANGED: GatewayView = { ...GATEWAY_OFF, enabled: true, listening: true, devicesChangeWhatRuns: true, devices: [PHONE], changes: [CHECKS] };

const banner = () => document.querySelector<HTMLElement>("[data-testid=remote-change]");
const gatewayWrites = (app: Mounted) => app.transport.sent.filter((request: Request) => request.type === "gateway.keep" || request.type === "gateway.revoke");

async function mount(gateway: GatewayView, role: "desktop" | "remote" = "desktop"): Promise<Mounted> {
  const app = mountApp({ fixture: seeded({ batch: null }), gateway, role });
  await waitFor(() => expect(document.querySelector<HTMLElement>("[data-hud]")?.dataset["state"]).toBe("waiting"));
  return app;
}

describe("a paired device's change of what runs, on the desktop (issue #10)", () => {
  test("the banner says what changed and from which device, in the HUD's banner slot", async () => {
    await mount(CHANGED);
    await waitFor(() => expect(banner()?.querySelector("[data-part=remote-change-text]")?.textContent).toBe("Checks changed from Chrome on Android."));
    expect(banner()?.getAttribute("role")).toBe("alert");
  });

  test("Keep closes the notice: gateway.keep of its doc", async () => {
    const app = await mount(CHANGED);
    await waitFor(() => expect(banner()).not.toBeNull());

    await userEvent.click(within(banner()!).getByRole("button", { name: "Keep" }));

    await waitFor(() => expect(gatewayWrites(app)).toEqual([{ type: "gateway.keep", req: expect.any(String), change: CHECKS.doc }]));
    await waitFor(() => expect(banner()).toBeNull());
  });

  test("Revoke asks first, then ends the device's access: gateway.revoke of its device", async () => {
    const app = await mount(CHANGED);
    await waitFor(() => expect(banner()).not.toBeNull());

    await userEvent.click(within(banner()!).getByRole("button", { name: "Revoke" }));
    const dialog = document.querySelector<HTMLDialogElement>("[data-part=revoke-change-dialog]")!;
    expect(dialog.open).toBe(true);
    expect(gatewayWrites(app)).toEqual([]);
    await userEvent.click(dialog.querySelector<HTMLElement>("[data-action=confirm]")!);

    await waitFor(() => expect(gatewayWrites(app)).toEqual([{ type: "gateway.revoke", req: expect.any(String), device: PHONE.id }]));
    await waitFor(() => expect(banner()).toBeNull());
  });

  test("a remote tab shows no notice, and a kept change none either", async () => {
    await mount(CHANGED, "remote");
    expect(banner()).toBeNull();
    unmountAll();
    await mount({ ...CHANGED, changes: [{ ...CHECKS, open: false }] });
    expect(banner()).toBeNull();
  });
});
