import { act, render, screen, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import "../index.css";
import { usePairing } from "../hooks/usePairing";
import { READ_ONLY_TAG, readOnlyLine } from "../model/role";
import { historyTime } from "../model/time";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { GATEWAY_OFF } from "../transport/fixture";
import { GatewaySection } from "./GatewaySection";
import { Button } from "./ui/Button";
import { DESKTOP_WINDOW, manualClock, mountApp, openSettings, PHONE_WINDOW, seeded, settingsDialog, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);
afterEach(() => page.viewport(...DESKTOP_WINDOW));
afterEach(() => {
  vi.restoreAllMocks();
});

const PHONE: DeviceView = { id: "00000000000000a1", name: "Phone", pairedAt: "2026-10-30T09:00:00Z", lastSeenAt: "2026-10-30T09:59:00Z", connected: false };
const LAPTOP: DeviceView = { id: "00000000000000b2", name: "Laptop", pairedAt: "2026-10-29T08:00:00Z", lastSeenAt: "2026-10-29T18:30:00Z", connected: false };
const WITH_DEVICES: GatewayView = { ...GATEWAY_OFF, devices: [PHONE, LAPTOP] };
const LISTENING: GatewayView = { ...GATEWAY_OFF, enabled: true, listening: true };
const LISTENING_WITH_DEVICES: GatewayView = { ...LISTENING, devices: [PHONE, LAPTOP] };
/** The device the tests pair, as the engine lists it once it took the code. */
const PIXEL: DeviceView = { id: "00000000000000c3", name: "Pixel 9", pairedAt: "2026-10-30T10:00:00Z", lastSeenAt: "2026-10-30T10:00:00Z", connected: true };

/** A harness's engine, which never restarts. */
const FIRST_GENERATION = () => 1;

const hud = () => document.querySelector<HTMLElement>("[data-hud]")!;
const section = () => document.querySelector<HTMLElement>("[data-part=gateway]")!;
const part = (name: string) => section().querySelector<HTMLElement>(`[data-part=${name}]`);
const action = (name: string) => section().querySelector<HTMLButtonElement>(`[data-action=${name}]`);
const toggle = () => within(section()).getByRole("switch") as HTMLButtonElement;
const portField = () => within(section()).getByRole("textbox", { name: "Port" }) as HTMLInputElement;
const nameField = () => within(section()).getByRole("textbox", { name: "Device name" }) as HTMLInputElement;
const openPair = () => action("open-pair")!;
const deviceRow = (name: string) => section().querySelector<HTMLElement>(`[data-device="${name}"]`)!;
const markOf = (label: string) => within(section()).getByRole("group", { name: label }).querySelector("[data-part=mark], [data-part=staged-mark]")?.textContent;

const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
const gatewayRequests = (app: Mounted) => app.transport.sent.filter((request: Request) => request.type.startsWith("gateway."));
const pairRequests = (app: Mounted) => app.transport.sent.filter((request: Request) => request.type === "gateway.pair");

/** Mounts the HUD on an empty workspace and opens Settings' Remote HUD, as `role` (the desktop by default). */
async function openGateway(options: { gateway?: GatewayView; role?: "desktop" | "remote"; failNext?: ErrorCode } = {}): Promise<Mounted> {
  const app = mountApp({ fixture: seeded({ batch: null }), ...options });
  await waitFor(() => expect(hud().dataset["state"]).toBe("waiting"));
  await openSettings("remote");
  return app;
}

/** Opens Pair a device and pairs `name`; resolves once its code shows. */
async function pairAs(name: string): Promise<void> {
  await userEvent.click(openPair());
  await userEvent.type(nameField(), `${name}{Enter}`);
  await waitFor(() => expect(part("pair-code")).not.toBeNull());
}

describe("the Remote HUD section, off", () => {
  test("its toggle is off on the default port, each row saying what holds, and stages turning it on with what that does", async () => {
    const app = await openGateway();
    expect(section().closest("dialog")).toBe(settingsDialog());
    expect(within(section()).getByRole("heading", { name: "Remote HUD" })).toBeTruthy();
    expect(toggle().getAttribute("aria-checked")).toBe("false");
    // Named by its setting; its word follows its state (M3).
    expect([toggle().textContent, within(section()).getByRole("switch", { name: "Remote HUD" })]).toEqual(["Off", toggle()]);
    expect(portField().value).toBe("18765");
    expect(markOf("Remote HUD")).toBe("default · no listener");
    expect(part("gateway-state")?.textContent).toBe("no listener");
    expect(markOf("Port")).toBe("default · 1024 or higher");

    await userEvent.click(toggle());

    expect([toggle().getAttribute("aria-checked"), toggle().textContent, toggle().dataset["tone"]]).toEqual(["true", "On", "staged"]);
    expect(markOf("Remote HUD")).toBe("STAGED · was off · no listener until Apply");
    // The mark says what Apply will do; the state stays, saying what is true now.
    expect(part("gateway-state")?.textContent).toBe("no listener");
    expect(bar()?.querySelector("[data-part=summary]")?.textContent).toBe("Remote HUD: off → on (starts a listener on 127.0.0.1:18765)");
    expect(gatewayRequests(app)).toEqual([]);

    await apply();

    await waitFor(() => expect(gatewayRequests(app)).toEqual([{ type: "gateway.set", req: expect.any(String), enabled: true, port: 18765 }]));
    await waitFor(() => expect(part("gateway-state")?.textContent).toBe("starting…"));
    expect(markOf("Remote HUD")).toBe("set here · default off · starting…");
    expect(toggle().getAttribute("aria-checked")).toBe("true");
  });

  test("shows the set-up's three steps, the command naming the live port, or the one staged", async () => {
    await openGateway({ gateway: { ...GATEWAY_OFF, port: 18800 } });
    const setUp = part("set-up")!;
    expect([...setUp.querySelectorAll("p")].map((line) => line.textContent)).toEqual([
      "1. Turn it on and Apply. The engine listens on 127.0.0.1 only.",
      "2. On this PC: tailscale serve --bg 18800",
      "3. Pair a device here, open the tailnet address on it, type the code.",
    ]);
    expect(setUp.textContent?.toUpperCase()).toContain("SET UP, 3 STEPS");

    await userEvent.clear(portField());
    await userEvent.type(portField(), "19000");
    expect(part("set-up-command")?.textContent).toBe("tailscale serve --bg 19000");
    // A port the engine would refuse names the live one still.
    await userEvent.clear(portField());
    await userEvent.type(portField(), "80");
    expect(part("set-up-command")?.textContent).toBe("tailscale serve --bg 18800");
  });

  test("Pair a device is shut while off, says when it opens, and the devices are kept", async () => {
    const app = await openGateway({ gateway: WITH_DEVICES });
    expect(within(section()).getByRole("group", { name: "Paired devices · pair and revoke act at once" }).contains(openPair())).toBe(true);
    expect(openPair().getAttribute("aria-disabled")).toBe("true");
    expect(part("pair-opens")?.textContent).toBe("Pairing opens once the listener is up. Off keeps your devices; on again needs no new pairing.");
    // The shut button names why: its description is that line.
    expect(openPair().getAttribute("aria-describedby")).toBe(part("pair-opens")!.id);
    expect(part("pair-opens")!.id).not.toBe("");
    expect([...section().querySelectorAll<HTMLElement>("[data-device]")].map((row) => row.dataset["device"])).toEqual(["Phone", "Laptop"]);
    await userEvent.click(openPair(), { force: true });
    expect(part("pair")).toBeNull();
    expect(gatewayRequests(app)).toEqual([]);
  });

  test("with no device it says so", async () => {
    await openGateway();
    expect(part("no-devices")?.textContent).toBe("No paired device");
  });
});

describe("the Remote HUD section, on", () => {
  test("each row's line: listening, the port's floor and what a new one does; no set-up; Pair a device opens", async () => {
    await openGateway({ gateway: LISTENING });
    expect(markOf("Remote HUD")).toBe("set here · default off · listening on 127.0.0.1:18765");
    expect(markOf("Port")).toBe("default · 1024 or higher · a new port closes every socket");
    expect(part("set-up")).toBeNull();
    expect(openPair().getAttribute("aria-disabled")).toBeNull();
    expect(openPair().getAttribute("aria-describedby")).toBeNull();
    expect(openPair().textContent).toBe("Pair a device");
    expect(part("pair-opens")).toBeNull();
  });

  test("a staged off keeps the live state beside its mark: still starting, not listening", async () => {
    await openGateway({ gateway: { ...LISTENING, listening: false } });
    await userEvent.click(toggle());
    expect(markOf("Remote HUD")).toBe("STAGED · was on · starting… until Apply");
    expect(part("gateway-state")?.textContent).toBe("starting…");
  });

  test("a staged off of a listening gateway says it listens until Apply", async () => {
    await openGateway({ gateway: LISTENING });
    await userEvent.click(toggle());
    expect(markOf("Remote HUD")).toBe("STAGED · was on · listening on 127.0.0.1:18765 until Apply");
    expect(part("gateway-state")?.textContent).toBe("listening on 127.0.0.1:18765");
  });

  test("the gateway's error is the section's banner, above the rows", async () => {
    const app = await openGateway({ gateway: LISTENING });
    act(() => app.transport.setGateway({ ...GATEWAY_OFF, enabled: true, error: "no web root" }));
    await waitFor(() => expect(part("gateway-state")?.textContent).toBe("The Remote HUD cannot start: no web root. Rebuild the app so the HUD's files are beside it."));
    const banner = part("gateway-state")!;
    expect(banner.getAttribute("role")).toBe("alert");
    expect(banner.compareDocumentPosition(toggle()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(markOf("Remote HUD")).toBe("set here · default off · not listening");
    expect(openPair().getAttribute("aria-disabled")).toBe("true");
  });

  test("a new port is staged with the toggle as it is; a port the engine would refuse says so before Apply", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await userEvent.clear(portField());
    await userEvent.type(portField(), "80{Enter}");
    expect(within(section()).getByText("Enter a port from 1024 to 65535.")).toBeTruthy();
    expect(gatewayRequests(app)).toEqual([]);
    expect(settingsDialog().open).toBe(true);

    await userEvent.clear(portField());
    await userEvent.type(portField(), "18800");
    expect(within(section()).queryByText("Enter a port from 1024 to 65535.")).toBeNull();
    expect(bar()?.querySelector("[data-part=summary]")?.textContent).toBe("Port: 18765 → 18800 (a new port: the listener moves)");
    await apply();

    await waitFor(() => expect(gatewayRequests(app)).toEqual([{ type: "gateway.set", req: expect.any(String), enabled: true, port: 18800 }]));
    await waitFor(() => expect(part("gateway-state")?.textContent).toBe("starting…"));
    expect(portField().value).toBe("18800");
  });

  test("a port and the toggle staged together go as one gateway.set", async () => {
    const app = await openGateway();
    await userEvent.clear(portField());
    await userEvent.type(portField(), "18800");
    await userEvent.click(toggle());

    await apply();

    await waitFor(() => expect(app.store.getSnapshot().snapshot?.gateway).toMatchObject({ enabled: true, port: 18800 }));
    expect(gatewayRequests(app).map((request) => request.type === "gateway.set" && [request.enabled, request.port])).toEqual([[true, 18800]]);
  });

  test("a refused gateway.set fails the bar with the engine's reason and keeps the port staged", async () => {
    const app = await openGateway({ failNext: "invalid" });
    await userEvent.clear(portField());
    await userEvent.type(portField(), "18800");

    await apply();

    await waitFor(() => expect(bar()?.querySelector("[data-part=reason]")?.textContent).toBe("Not applied: Port: injected failure."));
    expect(portField().value).toBe("18800");
    expect(app.store.getSnapshot().snapshot?.gateway.port).toBe(18765);
  });
});

describe("Pair a device, the section's second step", () => {
  test("opens on its name field in place of the rows, says where it is and what to do, and Cancel goes back", async () => {
    const app = await openGateway({ gateway: LISTENING_WITH_DEVICES });
    await userEvent.click(openPair());

    // The step's own head: where it is as its heading, what to do as its lead, said once (S-e).
    expect(within(section()).getByRole("heading", { name: "Remote HUD › Pair a device" })).toBeTruthy();
    expect(section().querySelectorAll("[data-part=pair-lead]")).toHaveLength(1);
    expect(part("pair-lead")?.textContent).toBe(
      "Open this machine's tailnet address on the new device and type the code there. One code at a time: a new one replaces this one.",
    );
    expect(document.activeElement).toBe(nameField());
    expect(within(section()).queryByRole("switch")).toBeNull();
    expect(openPair()).toBeNull();
    // The devices stay below the step.
    expect([...section().querySelectorAll<HTMLElement>("[data-device]")].map((row) => row.dataset["device"])).toEqual(["Phone", "Laptop"]);

    await userEvent.click(action("cancel-pair")!);
    expect(part("pair")).toBeNull();
    expect(document.activeElement).toBe(openPair());
    expect(gatewayRequests(app)).toEqual([]);
  });

  test("takes a device name, then shows its code in two groups, what it is for, and counts it down", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await userEvent.click(openPair());
    await userEvent.click(action("pair-device")!);
    expect(within(section()).getByText("A device name is 1 to 64 characters, not blank, with no control character.")).toBeTruthy();
    expect(gatewayRequests(app)).toEqual([]);

    await userEvent.type(nameField(), "Pixel 9{Enter}");

    await waitFor(() => expect(gatewayRequests(app)).toEqual([{ type: "gateway.pair", req: expect.any(String), name: "Pixel 9" }]));
    await waitFor(() => expect(part("pair-code")?.textContent).toBe("ABCD 2345"));
    expect(part("pair-for")?.textContent).toBe('Code for "Pixel 9"');
    expect(part("pair-countdown")?.textContent).toBe("Good for 5:00 · single use");
    expect(part("pair-next")?.textContent).toContain("this step closes");
    expect(settingsDialog().open).toBe(true);

    act(() => app.clock.advance(61_000));
    expect(part("pair-countdown")?.textContent).toBe("Good for 3:59 · single use");
  });

  test("a listener that went since the step opened sends no Pair", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await userEvent.click(openPair());
    act(() => app.transport.setGateway({ ...LISTENING, listening: false, error: "Address already in use (os error 98)" }));
    await waitFor(() => expect(action("pair-device")?.getAttribute("aria-disabled")).toBe("true"));
    // The step says why: the gateway's error is its banner there too.
    expect(part("gateway-state")?.textContent).toBe("Address already in use (os error 98)");
    expect(part("pair")).not.toBeNull();
    await userEvent.type(nameField(), "Pixel 9{Enter}");
    await userEvent.click(action("pair-device")!, { force: true });
    expect(pairRequests(app)).toEqual([]);
  });

  test("Copy puts the code on the clipboard; New code pairs the same name again", async () => {
    const written = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");

    await userEvent.click(action("copy-pair-code")!);
    expect(written).toHaveBeenCalledWith("ABCD2345");

    await userEvent.click(action("new-pair-code")!);
    await waitFor(() => expect(pairRequests(app).map((request) => request.type === "gateway.pair" && request.name)).toEqual(["Pixel 9", "Pixel 9"]));
    // The engine's second code is another: the new one shows.
    await waitFor(() => expect(part("pair-code")?.textContent).toBe("EFGH 6789"));
    await userEvent.click(action("copy-pair-code")!);
    expect(written).toHaveBeenLastCalledWith("EFGH6789");
  });

  test("while a new code is on its way the old one shows no more, nor Copy: the engine replaces it on receipt", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    const release = app.transport.hold();
    await userEvent.click(action("new-pair-code")!);

    await waitFor(() => expect(part("pair-code")).toBeNull());
    expect(action("copy-pair-code")).toBeNull();
    expect(part("pair-replacing")?.textContent).toBe('Getting a new code for "Pixel 9"…');
    expect(part("pair-for")?.textContent).toBe('Code for "Pixel 9"');

    await act(async () => release());
    await waitFor(() => expect(part("pair-code")?.textContent).toBe("EFGH 6789"));
    expect(part("pair-replacing")).toBeNull();
  });

  test("a refused new code shows the one the engine still holds again", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    app.transport.failNext("invalid");
    await userEvent.click(action("new-pair-code")!);
    await waitFor(() => expect(part("pair-reasons")?.textContent).toBe("injected failure"));
    expect(part("pair-code")?.textContent).toBe("ABCD 2345");
  });

  test("a copy the browser refuses says so in the notice", async () => {
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
    await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    await userEvent.click(action("copy-pair-code")!);
    await waitFor(() => expect(screen.getByTestId("banner").textContent).toContain("The code was not copied"));
  });

  test("Cancel drops the code: the step opens again on its name field", async () => {
    await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    await userEvent.click(action("cancel-pair")!);
    await userEvent.click(openPair());
    expect(part("pair-code")).toBeNull();
    expect(nameField()).toBeTruthy();
  });

  test("the code goes at its expiry and is not kept", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");

    act(() => app.clock.advance(5 * 60_000));

    await waitFor(() => expect(part("pair-code")).toBeNull());
    expect(part("pair-countdown")).toBeNull();
    expect(nameField()).toBeTruthy();
    // It says why, and holds no code.
    expect(part("pair-expired")?.textContent).toBe("The code for Pixel 9 expired; pair again for a new one.");
    await userEvent.click(action("cancel-pair")!);
    await userEvent.click(openPair());
    expect(part("pair-code")).toBeNull();
    // Leaving the step cleared the note.
    expect(part("pair-expired")).toBeNull();
  });

  test("the expiry's note goes at the next Pair", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    act(() => app.clock.advance(5 * 60_000));
    await waitFor(() => expect(part("pair-expired")).not.toBeNull());
    // Held: the fake engine's clock does not move, so its next code would be born expired.
    const release = app.transport.hold();
    await userEvent.type(nameField(), "Pixel 9{Enter}");
    await waitFor(() => expect(action("pair-device")?.textContent).toBe("Pairing…"));
    expect(part("pair-expired")).toBeNull();
    await act(async () => release());
  });

  test("an engine restart drops the code: the new engine never held it", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");

    act(() => app.transport.restart());

    await waitFor(() => expect(part("pair-code")).toBeNull());
    expect(nameField()).toBeTruthy();
    expect(part("pair-expired")).toBeNull();
  });

  test("the code goes when the gateway goes off, and on again brings it not back", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");

    act(() => app.transport.setGateway(GATEWAY_OFF));
    await waitFor(() => expect(part("pair")).toBeNull());
    act(() => app.transport.setGateway(LISTENING));

    await waitFor(() => expect(openPair().getAttribute("aria-disabled")).toBeNull());
    await userEvent.click(openPair());
    expect(part("pair-code")).toBeNull();
    expect(nameField()).toBeTruthy();
  });

  test("once the device paired with it the step closes by itself, the list shows it connected, and a revoke brings no code back", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");

    act(() => app.transport.setGateway({ ...LISTENING, devices: [PIXEL] }));

    await waitFor(() => expect(part("pair")).toBeNull());
    expect(part("pair-code")).toBeNull();
    expect(part("paired")?.textContent).toBe("Pixel 9 is paired.");
    expect(deviceRow("Pixel 9").querySelector("[data-part=connected-now]")?.textContent).toBe(" · connected now");
    expect(document.activeElement).toBe(openPair());

    act(() => app.transport.setGateway(LISTENING));
    await waitFor(() => expect(part("no-devices")).not.toBeNull());
    await userEvent.click(openPair());
    expect(part("pair-code")).toBeNull();
    expect(part("paired")).toBeNull();
  });

  test("a device of another name that came meanwhile is not this code's", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    act(() => app.transport.setGateway({ ...LISTENING, devices: [{ ...PIXEL, name: "Laptop" }] }));
    await waitFor(() => expect(deviceRow("Laptop")).toBeTruthy());
    expect(part("pair-code")?.textContent).toBe("ABCD 2345");
  });

  test("Settings closed drops the code, and a reply that lands after the close shows none", async () => {
    const app = await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    await userEvent.click(settingsDialog().querySelector<HTMLElement>("[data-action=close-dialog]")!);
    await openSettings("remote");
    expect(part("pair")).toBeNull();
    await userEvent.click(openPair());
    expect(part("pair-code")).toBeNull();

    const release = app.transport.hold();
    await userEvent.clear(nameField());
    await userEvent.type(nameField(), "Tablet{Enter}");
    await userEvent.click(settingsDialog().querySelector<HTMLElement>("[data-action=close-dialog]")!);
    await act(async () => release());
    await openSettings("remote");
    await userEvent.click(openPair());
    expect(part("pair-code")).toBeNull();
    expect(action("pair-device")?.textContent).toBe("Pair");
  });

  test("a malformed pair result shows why, in the section and the notice, and no code", async () => {
    // The engine's reply breaks the contract: no code, no expiry.
    const send = (request: Request) => Promise.resolve<Reply>({ req: request.req, ok: true, rev: 1, result: { code: 12 } });
    const notices: (string | null)[] = [];
    const onNotice = (text: string | null) => notices.push(text);
    const clock = manualClock("2026-10-30T10:00:00Z");
    function Harness() {
      const pairing = usePairing({ send, onNotice, gateway: LISTENING, clock, readGeneration: FIRST_GENERATION });
      return <GatewaySection gateway={LISTENING} settings={[]} onStage={() => {}} send={send} clock={clock} role="desktop" pairing={pairing} onNotice={onNotice} />;
    }
    render(<Harness />);
    await userEvent.click(openPair());
    await userEvent.type(nameField(), "Pixel 9{Enter}");
    await waitFor(() => expect(part("pair-reasons")?.textContent).toBe("the engine's pairing code is malformed"));
    expect(part("pair-code")).toBeNull();
    expect(notices.at(-1)).toBe("Pair not sent: the engine's pairing code is malformed");
  });

  test("on the phone the step is a screen with its own Back, which keeps the code; Escape leaves the step first", async () => {
    await page.viewport(...PHONE_WINDOW);
    await openGateway({ gateway: LISTENING });
    await pairAs("Pixel 9");
    expect(settingsDialog().querySelector("[data-action=back-to-sections]")).toBeNull();
    expect(within(settingsDialog().querySelector<HTMLElement>(":scope > div")!).getByRole("heading", { name: "Pair a device" })).toBeTruthy();
    expect(part("pair")?.textContent).not.toContain("Remote HUD › Pair a device");

    await userEvent.click(settingsDialog().querySelector<HTMLElement>("[data-action=back-to-remote]")!);
    expect(part("pair")).toBeNull();
    expect(settingsDialog().querySelector("[data-action=back-to-sections]")).not.toBeNull();
    await userEvent.click(openPair());
    expect(part("pair-code")?.textContent).toBe("ABCD 2345");

    await userEvent.keyboard("{Escape}");
    expect([settingsDialog().open, part("pair"), part("pair-code")]).toEqual([true, null, null]);
    expect(settingsDialog().querySelector("[data-action=back-to-sections]")).not.toBeNull();
    await userEvent.keyboard("{Escape}");
    expect(section()).toBeNull();
  });
});

describe("the paired devices", () => {
  test("each with when it was paired and last seen, connected now while it holds a socket; Revoke asks first, then revokes it", async () => {
    const app = await openGateway({ gateway: { ...LISTENING, devices: [{ ...PHONE, connected: true }, LAPTOP] } });
    expect([...section().querySelectorAll<HTMLElement>("[data-device]")].map((row) => row.dataset["device"])).toEqual(["Phone", "Laptop"]);
    // The viewer's clock: "hh:mm" today, the weekday first within the week (`historyTime`).
    const now = app.clock.now();
    expect(deviceRow("Phone").querySelector("[data-part=device-times]")?.textContent).toBe(
      `paired ${historyTime(PHONE.pairedAt, now)} · last seen ${historyTime(PHONE.lastSeenAt, now)}`,
    );
    expect(deviceRow("Laptop").querySelector("[data-part=device-times]")?.textContent).toBe(
      `paired ${historyTime(LAPTOP.pairedAt, now)} · last seen ${historyTime(LAPTOP.lastSeenAt, now)}`,
    );
    expect(deviceRow("Phone").querySelector("[data-part=connected-now]")?.textContent).toBe(" · connected now");
    expect(deviceRow("Laptop").querySelector("[data-part=connected-now]")).toBeNull();

    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    const ask = screen.getByRole("dialog", { name: "Revoke Phone?" }) as HTMLDialogElement;
    expect(ask.open).toBe(true);
    await userEvent.click(within(ask).getByRole("button", { name: "Revoke" }));

    await waitFor(() => expect(gatewayRequests(app)).toEqual([{ type: "gateway.revoke", req: expect.any(String), device: PHONE.id }]));
    await waitFor(() => expect(section().querySelector('[data-device="Phone"]')).toBeNull());
  });

  test("a Revoke on its way says so on its row's button until the row goes", async () => {
    const app = await openGateway({ gateway: WITH_DEVICES });
    const release = app.transport.hold();
    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Phone?" })).getByRole("button", { name: "Revoke" }));
    const revoke = within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" });
    await waitFor(() => expect([revoke.textContent, revoke.getAttribute("aria-disabled")]).toEqual(["Revoking…", "true"]));
    // A second press asks nothing while the first is on its way.
    await userEvent.click(revoke, { force: true });
    expect(screen.queryByRole("dialog", { name: "Revoke Phone?" })).toBeNull();
    act(release);
    await waitFor(() => expect(section().querySelector('[data-device="Phone"]')).toBeNull());
    expect(gatewayRequests(app).filter((request) => request.type === "gateway.revoke")).toHaveLength(1);
  });

  test("after a Revoke the focus goes to the next row's Revoke, and with none left to Pair a device", async () => {
    await openGateway({ gateway: LISTENING_WITH_DEVICES });
    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Phone?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(section().querySelector('[data-device="Phone"]')).toBeNull());
    expect(document.activeElement).toBe(within(deviceRow("Laptop")).getByRole("button", { name: "Revoke Laptop" }));

    await userEvent.click(within(deviceRow("Laptop")).getByRole("button", { name: "Revoke Laptop" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Laptop?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(part("no-devices")).not.toBeNull());
    expect(document.activeElement).toBe(openPair());
  });

  test("while off, the last Revoke hands the focus to the shut Pair a device, which opens nothing", async () => {
    const app = await openGateway({ gateway: { ...GATEWAY_OFF, devices: [PHONE] } });
    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Phone?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(part("no-devices")).not.toBeNull());
    expect(document.activeElement).toBe(openPair());
    await userEvent.keyboard("{Enter}");
    expect(part("pair")).toBeNull();
    expect(pairRequests(app)).toEqual([]);
  });

  test("a refused Revoke keeps the focus on its own Revoke, whose row stays, and shows the engine's reason", async () => {
    await openGateway({ gateway: WITH_DEVICES, failNext: "not_found" });
    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Phone?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(part("gateway-reasons")?.textContent).toBe("injected failure"));
    expect(document.activeElement).toBe(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    expect(screen.getByTestId("banner").textContent).toBe("Revoke not sent: injected failure");
  });
});

describe("the paired devices under the pairing step", () => {
  test("a refused Revoke shows the engine's reason there too", async () => {
    await openGateway({ gateway: LISTENING_WITH_DEVICES, failNext: "not_found" });
    await userEvent.click(openPair());
    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Phone?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(part("gateway-reasons")?.textContent).toBe("injected failure"));
    expect(part("pair")).not.toBeNull();
  });

  test("the last Revoke from under the step hands the focus to the step's name field", async () => {
    await openGateway({ gateway: { ...LISTENING, devices: [PHONE] } });
    await userEvent.click(openPair());
    await userEvent.click(within(deviceRow("Phone")).getByRole("button", { name: "Revoke Phone" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Phone?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(part("no-devices")).not.toBeNull());
    expect(document.activeElement).toBe(nameField());
  });
});

describe("the Remote HUD section on a remote client", () => {
  test("it is read-only: on or off and the port as text, the state and the devices, no control, and the lock's line", async () => {
    const app = await openGateway({ role: "remote", gateway: { ...LISTENING_WITH_DEVICES, devices: [{ ...PHONE, connected: true }, LAPTOP] } });
    const controls = [...section().querySelectorAll("button, input, [role=switch]")].filter((control) => control.closest("dialog") === section().closest("dialog"));
    expect(controls).toEqual([]);
    expect([part("read-only-tag")?.textContent, part("read-only")?.textContent]).toEqual([READ_ONLY_TAG, readOnlyLine("gateway")]);
    expect(section().querySelector("svg")).not.toBeNull();
    expect(within(section()).getByText("Remote HUD", { selector: "dt" }).nextElementSibling?.textContent).toBe("on");
    expect(within(section()).getByText("Port", { selector: "dt" }).nextElementSibling?.textContent).toBe("18765");
    expect(part("gateway-state")?.textContent).toBe("listening on 127.0.0.1:18765");
    expect(openPair()).toBeNull();
    expect(part("set-up")).toBeNull();
    expect([...section().querySelectorAll<HTMLElement>("[data-device]")].map((row) => row.dataset["device"])).toEqual(["Phone", "Laptop"]);
    // Connected now reads the same from anywhere; the tab's own device is not marked (the gateway gives it no name).
    expect(deviceRow("Phone").querySelector("[data-part=connected-now]")?.textContent).toBe(" · connected now");
    expect([...section().querySelectorAll("[data-device]")].map((row) => row.textContent?.toLowerCase()).join(" ")).not.toContain("this device");
    expect(gatewayRequests(app)).toEqual([]);
  });

  test("the gateway's error is its banner there too", async () => {
    await openGateway({ role: "remote", gateway: { ...LISTENING, listening: false, error: "Address already in use (os error 98)" } });
    expect(part("gateway-state")?.getAttribute("role")).toBe("alert");
    expect(part("gateway-state")?.textContent).toBe("Address already in use (os error 98)");
  });

  test("a step left open shows nothing to pair from: no step, no code, nothing sent", async () => {
    const send = vi.fn((request: Request) => Promise.resolve<Reply>({ req: request.req, ok: true, rev: 1, result: { code: "ABCD2345", expiresAt: "2026-10-30T10:05:00Z" } }));
    const clock = manualClock("2026-10-30T10:00:00Z");
    function Harness() {
      const pairing = usePairing({ send, onNotice: () => {}, gateway: LISTENING, clock, readGeneration: FIRST_GENERATION });
      return (
        <>
          <Button data-testid="open-step" onClick={pairing.show}>
            Open
          </Button>
          <GatewaySection gateway={LISTENING} settings={[]} onStage={() => {}} send={send} clock={clock} role="remote" pairing={pairing} onNotice={() => {}} />
        </>
      );
    }
    render(<Harness />);
    await userEvent.click(screen.getByTestId("open-step"));
    expect(part("pair")).toBeNull();
    expect(section().querySelector("input")).toBeNull();
    expect(send).not.toHaveBeenCalled();
  });

  test("the desktop has no lock and every control", async () => {
    await openGateway({ gateway: LISTENING });
    expect(part("read-only")).toBeNull();
    expect(toggle().disabled).toBe(false);
    expect(portField().disabled).toBe(false);
    expect(openPair().getAttribute("aria-disabled")).toBeNull();
  });
});
