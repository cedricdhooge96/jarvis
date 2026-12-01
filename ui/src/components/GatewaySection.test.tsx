import { act, screen, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import { renderUnicode } from "uqr";
import "../index.css";
import { DEVICE_MAY_CHANGE_LINE, DEVICE_MAY_LINE, DEVICES_CHANGE_WORDS, NO_TAILSCALE_LINE, PAIR_BY_ITSELF_NOTE, PAIRS_AGAIN_LINE, QR_LINE, TAILSCALE_DOWNLOAD, WINDOWS_PAIR_LINE } from "../model/gateway";
import { READ_ONLY_TAG, readOnlyLine } from "../model/role";
import { historyTime } from "../model/time";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Request } from "../protocol/generated/Request";
import { FIXTURE_PAIRING_CODE, GATEWAY_OFF } from "../transport/fixture";
import { DESKTOP_WINDOW, mountApp, openSettings, seeded, settingsDialog, unmountAll, type Mounted } from "./test-support";
import { QR_BORDER } from "./ui/QrCode";

afterEach(unmountAll);
afterEach(() => page.viewport(...DESKTOP_WINDOW));
afterEach(() => {
  vi.restoreAllMocks();
});

/** Invented values with the reserved suffix (global constraints: no private value, never a real tailnet name). */
const LOGIN = "user@example.invalid";
const DNS_NAME = "desk.tail-example.invalid";
const ADDRESS = `https://${DNS_NAME}`;
const PAIR_URL = `${ADDRESS}/#pair=${FIXTURE_PAIRING_CODE}`;

const PHONE: DeviceView = { id: "00000000000000a1", name: "Safari on iPhone", pairedBy: "itself", pairedAt: "2026-10-30T09:00:00Z", lastSeenAt: "2026-10-30T09:59:00Z", connected: false };
const LAPTOP: DeviceView = { id: "00000000000000b2", name: "Chrome on Windows", pairedBy: "code", pairedAt: "2026-10-29T08:00:00Z", lastSeenAt: "2026-10-29T18:30:00Z", connected: false };

/** Off, Tailscale found and signed in, on Mac or Linux (the Tailscale-only channel). */
const FOUND: GatewayView = { ...GATEWAY_OFF, channel: "socket", tailscale: { state: { kind: "running" }, dnsName: DNS_NAME, login: LOGIN, tagged: false, serve: { kind: "off" } } };
/** On, served at the desktop's address. */
const SERVED: GatewayView = { ...FOUND, enabled: true, listening: true, tailscale: { ...FOUND.tailscale, serve: { kind: "on", url: ADDRESS } } };

const section = () => document.querySelector<HTMLElement>("[data-part=gateway]")!;
const part = (name: string) => section().querySelector<HTMLElement>(`[data-part=${name}]`);
const action = (name: string) => section().querySelector<HTMLButtonElement>(`[data-action=${name}]`);
const deviceRow = (name: string) => section().querySelector<HTMLElement>(`[data-device="${name}"]`)!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
/** The Remote HUD's writes the section sent: RE-CHECK's reads (`remote.check`) left out. */
const remoteRequests = (app: Mounted) => app.transport.sent.filter((request: Request) => (request.type.startsWith("gateway.") || request.type.startsWith("remote.")) && request.type !== "remote.check");
const checkRequests = (app: Mounted) => app.transport.sent.filter((request: Request) => request.type === "remote.check");
const pairRequests = (app: Mounted) => app.transport.sent.filter((request: Request) => request.type === "gateway.pair");

/** The QR code's dark modules as rows of `█` and `░`, read back from its path (`QrCode`). */
function drawnQr(): string {
  const svg = within(section()).getByRole("img", { name: "QR code to pair a phone" });
  const size = Number(svg.getAttribute("viewBox")?.split(" ")[2]);
  const rows = Array.from({ length: size }, () => Array.from({ length: size }, () => "░"));
  for (const [, x, y] of (svg.querySelector("[data-part=qr-modules]")?.getAttribute("d") ?? "").matchAll(/M(\d+) (\d+)h1v1h-1z/g)) {
    rows[Number(y)]![Number(x)] = "█";
  }
  return rows.map((row) => row.join("")).join("\n");
}

type Open = { gateway?: GatewayView; role?: "desktop" | "remote"; failNext?: ErrorCode; pairUrl?: string | null };

/**
 * Mounts the HUD on an empty workspace with `gateway`, gives the fake engine's `gateway.pair` its reply (a code good
 * for 10 minutes from the HUD's clock, at `pairUrl`), and opens Settings' Remote HUD as `role`.
 */
async function openGateway({ gateway = GATEWAY_OFF, role, failNext, pairUrl = PAIR_URL }: Open = {}): Promise<Mounted> {
  const app = mountApp({ fixture: seeded({ batch: null }), gateway, ...(role === undefined ? {} : { role }), ...(failNext === undefined ? {} : { failNext }) });
  app.transport.setReply("gateway.pair", { ok: true, result: { code: FIXTURE_PAIRING_CODE, expiresAt: new Date(app.clock.now() + 10 * 60_000).toISOString(), url: pairUrl } });
  app.transport.setReply("remote.check", { ok: true });
  await waitFor(() => expect(document.querySelector<HTMLElement>("[data-hud]")?.dataset["state"]).toBe("waiting"));
  await openSettings("remote");
  return app;
}

describe("the Remote HUD section, off", () => {
  test("no_tailscale_explains_and_links_to_the_download", async () => {
    const app = await openGateway();
    expect(within(section()).getByRole("heading", { name: "Remote HUD" })).toBeTruthy();
    expect(part("tailscale-line")?.textContent).toBe(NO_TAILSCALE_LINE);
    const link = within(section()).getByRole("link", { name: "Get Tailscale" });
    expect(link.getAttribute("href")).toBe(TAILSCALE_DOWNLOAD);
    // No address, no QR code, no turn-on, and the switch cannot turn it on.
    expect([part("address"), part("qr-code"), action("remote-on")]).toEqual([null, null, null]);
    const toggle = within(section()).getByRole("switch", { name: "Open Jarvis on your phone" }) as HTMLButtonElement;
    expect([toggle.getAttribute("aria-checked"), toggle.disabled]).toEqual(["false", true]);
    expect(within(section()).getByRole("button", { name: "Re-check" })).toBe(action("remote-check"));
    expect(remoteRequests(app)).toEqual([]);
  });

  // Board 7.4, Ruling P6-R5 (Task 9): the section reads Tailscale once as it opens, and RE-CHECK reads it again.
  test("re_check_sends_remote_check", async () => {
    const app = await openGateway();
    await waitFor(() => expect(checkRequests(app)).toEqual([{ type: "remote.check", req: expect.any(String) }]));

    await userEvent.click(within(section()).getByRole("button", { name: "Re-check" }));

    await waitFor(() => expect(checkRequests(app)).toHaveLength(2));
    expect(remoteRequests(app)).toEqual([]);
    expect(bar()).toBeNull();
  });

  test("a remote client has no re_check and sends none", async () => {
    const app = await openGateway({ role: "remote" });
    expect(within(section()).queryByRole("button", { name: "Re-check" })).toBeNull();
    expect(checkRequests(app)).toEqual([]);
  });

  test("tailscale_found_shows_turn_on_with_tailscale", async () => {
    await openGateway({ gateway: FOUND });
    expect(part("tailscale-line")?.textContent).toBe("Tailscale found on this computer");
    expect(part("tailscale-found")?.textContent).toBe("Found");
    expect(within(section()).queryByRole("link", { name: "Get Tailscale" })).toBeNull();
    expect(within(section()).getByRole("button", { name: "Turn on with Tailscale" })).toBe(action("remote-on"));
    expect(part("turn-on-line")?.textContent).toBe("Jarvis runs the serve command itself.");
    expect(action("remote-off")).toBeNull();
  });

  test("turn_on_sends_remote_on", async () => {
    const app = await openGateway({ gateway: FOUND });
    app.transport.setReply("remote.on", { ok: true });
    await userEvent.click(action("remote-on")!);
    await waitFor(() => expect(remoteRequests(app)).toEqual([{ type: "remote.on", req: expect.any(String) }]));
    // An action, not a setting: nothing waits for Apply.
    expect(bar()).toBeNull();

    // The switch line sends the same action; on, it is TURN OFF.
    act(() => app.transport.setGateway(SERVED));
    await waitFor(() => expect(within(section()).getByRole("switch", { name: "Open Jarvis on your phone" }).getAttribute("aria-checked")).toBe("true"));
    app.transport.setReply("remote.off", { ok: true });
    await userEvent.click(within(section()).getByRole("switch", { name: "Open Jarvis on your phone" }));
    await waitFor(() => expect(remoteRequests(app).filter(({ type }) => type.startsWith("remote."))).toEqual([{ type: "remote.on", req: expect.any(String) }, { type: "remote.off", req: expect.any(String) }]));
  });

  test("a refused turn-on says why, in the section and the notice", async () => {
    await openGateway({ gateway: FOUND });
    await userEvent.click(action("remote-on")!);
    await waitFor(() => expect(part("remote-reasons")?.textContent).toBe("the fixture has no reply for remote.on"));
    expect(screen.getByTestId("banner").textContent).toBe("Turn on not sent: the fixture has no reply for remote.on");
  });

  test("an off Remote HUD on a store that was on keeps TURN OFF, whatever Tailscale says", async () => {
    const app = await openGateway({ gateway: { ...GATEWAY_OFF, enabled: true, listening: true } });
    expect(part("gateway-state")?.textContent).toBe("listening on 127.0.0.1:18765");
    app.transport.setReply("remote.off", { ok: true });
    await userEvent.click(within(section()).getByRole("button", { name: "Turn off" }));
    await waitFor(() => expect(remoteRequests(app)).toEqual([{ type: "remote.off", req: expect.any(String) }]));
  });
});

describe("the Remote HUD section, on", () => {
  // Final review I4: a v0.3.0 store on, with Jarvis's old loopback handler, reads serve `off` on a Mac.
  test("on with tailscale running and serve off offers turn on with tailscale beside turn off", async () => {
    const app = await openGateway({ gateway: { ...FOUND, enabled: true, listening: true } });
    expect(within(section()).getByRole("button", { name: "Turn off" })).toBe(action("remote-off"));
    expect(within(section()).getByRole("button", { name: "Turn on with Tailscale" })).toBe(action("remote-on"));
    expect(part("turn-on-line")?.textContent).toBe("Jarvis runs the serve command itself.");
    app.transport.setReply("remote.on", { ok: true });
    await userEvent.click(action("remote-on")!);
    await waitFor(() => expect(remoteRequests(app)).toEqual([{ type: "remote.on", req: expect.any(String) }]));
  });

  test("serve_failed_shows_tailscales_words_and_its_link", async () => {
    const link = "https://login.tail-example.invalid/f/serve?node=n1";
    await openGateway({ gateway: { ...SERVED, tailscale: { ...SERVED.tailscale, serve: { kind: "failed", reason: "Serve is not enabled on your tailnet.", link, command: "sudo tailscale set --operator=$USER" } } } });
    const failed = part("serve-failed")!;
    expect(failed.getAttribute("role")).toBe("alert");
    expect(failed.textContent).toContain("Serve is not enabled on your tailnet.");
    expect(within(section()).getByRole("link", { name: "Open Tailscale's page" }).getAttribute("href")).toBe(link);
    expect(part("serve-command")?.textContent).toBe("sudo tailscale set --operator=$USER");
    expect(getComputedStyle(failed).borderTopColor).toBe("rgb(255, 90, 102)");
    // A serve that failed makes no QR code.
    expect(part("qr-code")).toBeNull();
    expect(within(section()).getByRole("button", { name: "Turn off" })).toBeTruthy();
  });

  test("the_pair_card_shows_under_the_qr_code_in_settings", async () => {
    const app = await openGateway({ gateway: SERVED });
    await waitFor(() => expect(part("qr-code")).not.toBeNull());
    const now = app.clock.now();
    const ask = { id: "k1", name: "Safari on iPhone", askedAt: new Date(now - 60_000).toISOString(), expiresAt: new Date(now + 9 * 60_000).toISOString() };

    // The phone pressed Pair while the user looks at the QR code: the modal dialog shows the card itself (Ruling P6-R6).
    act(() => app.transport.setGateway({ ...SERVED, asks: [ask] }));

    await waitFor(() => expect(section().querySelector("[data-part=pair-card]")).not.toBeNull());
    const card = section().querySelector<HTMLElement>("[data-part=pair-card]")!;
    expect(part("qr-code")!.compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(card).getByRole("heading", { name: "Safari on iPhone asks to pair." })).toBeVisible();
    // No live region here: the HUD's mount names the ask, once.
    expect(section().querySelector("[role=status][data-part=pair-announce]")).toBeNull();
    app.transport.setReply("gateway.answer", { ok: true });
    await userEvent.click(within(card).getByRole("button", { name: "Pair" }));
    await waitFor(() => expect(app.transport.sent.filter((request: Request) => request.type === "gateway.answer")).toEqual([expect.objectContaining({ ask: "k1", pair: true })]));
  });

  test("on_shows_the_address_and_a_qr_code_that_holds_the_pair_url", async () => {
    const app = await openGateway({ gateway: SERVED });
    expect(part("address")?.textContent).toBe(ADDRESS);
    expect(within(section()).getByRole("button", { name: "Copy the address" })).toBeTruthy();
    // The code is asked once, by itself, with no name (D5), and the picture holds the engine's pair address.
    await waitFor(() => expect(part("qr-code")).not.toBeNull());
    expect(pairRequests(app)).toEqual([{ type: "gateway.pair", req: expect.any(String) }]);
    expect(drawnQr()).toBe(renderUnicode(PAIR_URL, { ecc: "M", border: QR_BORDER, blackChar: "█", whiteChar: "░" }));
    expect(part("qr-line")?.textContent).toBe(QR_LINE);
    // The code in two groups, for a device with no camera.
    expect(part("pair-code")?.textContent).toBe("ABCD 2345");

    const written = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
    await userEvent.click(within(section()).getByRole("button", { name: "Copy the address" }));
    expect(written).toHaveBeenCalledWith(ADDRESS);
  });

  test("with no pair address yet the code shows in two groups and no picture", async () => {
    await openGateway({ gateway: SERVED, pairUrl: null });
    await waitFor(() => expect(part("pair-code")?.textContent).toBe("ABCD 2345"));
    expect(part("qr-code")).toBeNull();
  });

  test("the_qr_code_counts_down_ten_minutes_and_offers_a_new_one", async () => {
    const app = await openGateway({ gateway: SERVED });
    await waitFor(() => expect(part("pair-countdown")?.textContent).toBe("Good for 10:00 · single use"));
    act(() => app.clock.advance(4 * 60_000));
    await waitFor(() => expect(part("pair-countdown")?.textContent).toBe("Good for 6:00 · single use"));
    expect(action("new-qr-code")).toBeNull();

    act(() => app.clock.advance(6 * 60_000));

    await waitFor(() => expect(part("qr-code")).toBeNull());
    expect([part("pair-code"), part("pair-countdown")]).toEqual([null, null]);
    expect(part("qr-expired")?.textContent).toBe("The QR code expired.");
    // Never a second ask by itself: the user asks for the new one.
    expect(pairRequests(app)).toHaveLength(1);
    // The engine's next code, good for 10 minutes from now.
    app.transport.setReply("gateway.pair", { ok: true, result: { code: "EFGH6789", expiresAt: new Date(app.clock.now() + 10 * 60_000).toISOString(), url: `${ADDRESS}/#pair=EFGH6789` } });
    await userEvent.click(within(section()).getByRole("button", { name: "New QR code" }));
    await waitFor(() => expect(part("pair-code")?.textContent).toBe("EFGH 6789"));
    expect(part("qr-code")).not.toBeNull();
    expect(pairRequests(app)).toHaveLength(2);
  });

  test("once a device paired with the code, or the engine restarted, New QR code asks for the next one", async () => {
    const app = await openGateway({ gateway: SERVED });
    await waitFor(() => expect(part("pair-code")).not.toBeNull());
    act(() => app.transport.setGateway({ ...SERVED, devices: [{ ...LAPTOP, connected: true }] }));
    await waitFor(() => expect(part("pair-code")).toBeNull());
    await userEvent.click(within(section()).getByRole("button", { name: "New QR code" }));
    await waitFor(() => expect(part("pair-code")).not.toBeNull());
    expect(pairRequests(app)).toHaveLength(2);

    act(() => app.transport.restart());
    await waitFor(() => expect(part("pair-code")).toBeNull());
    expect(within(section()).getByRole("button", { name: "New QR code" })).toBeTruthy();
    expect(pairRequests(app)).toHaveLength(2);
  });

  test("a refused code is asked for no more by itself; New QR code asks again", async () => {
    const app = await openGateway({ gateway: SERVED, failNext: "invalid" });
    await waitFor(() => expect(part("pair-reasons")?.textContent).toBe("injected failure"));
    expect(pairRequests(app)).toHaveLength(1);
    await userEvent.click(within(section()).getByRole("button", { name: "New QR code" }));
    await waitFor(() => expect(part("qr-code")).not.toBeNull());
    expect(pairRequests(app)).toHaveLength(2);
  });

  test("there_is_no_this_network_only_address", async () => {
    await openGateway({ gateway: SERVED });
    await waitFor(() => expect(part("qr-code")).not.toBeNull());
    expect(section().textContent?.toLowerCase()).not.toContain("this network only");
    // The one address is Tailscale's: no loopback or local network address to open on another device.
    expect(section().querySelectorAll("[data-part=address]")).toHaveLength(1);
    expect(part("address")?.textContent).not.toMatch(/127\.0\.0\.1|localhost|192\.168\./);
  });

  test("there_is_no_device_name_field", async () => {
    await openGateway({ gateway: SERVED });
    await waitFor(() => expect(part("qr-code")).not.toBeNull());
    expect(within(section()).queryByRole("textbox")).toBeNull();
    expect([action("open-pair"), part("device-name"), part("pair")]).toEqual([null, null, null]);
  });

  test("pair_by_itself_waits_for_apply", async () => {
    const app = await openGateway({ gateway: SERVED });
    const row = within(section()).getByRole("group", { name: "Pair by itself" });
    expect(row.textContent).toContain(`Devices on your Tailscale, signed in as ${LOGIN}: pair by themselves`);
    expect(part("pair-by-itself-note")?.textContent).toBe(PAIR_BY_ITSELF_NOTE);
    const toggle = within(row).getByRole("switch");
    expect(toggle.getAttribute("aria-checked")).toBe("true");

    await userEvent.click(toggle);

    expect([toggle.getAttribute("aria-checked"), toggle.dataset["tone"]]).toEqual(["false", "staged"]);
    expect(bar()?.querySelector("[data-part=summary]")?.textContent).toBe("Pair by itself: on → off");
    expect(remoteRequests(app).filter(({ type }) => type === "gateway.set")).toEqual([]);

    await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

    // The switch alone goes: turning the Remote HUD on and off is an action (D7), which an Apply never undoes.
    await waitFor(() => expect(remoteRequests(app).filter(({ type }) => type === "gateway.set")).toEqual([{ type: "gateway.set", req: expect.any(String), pairByItself: false, devicesChangeWhatRuns: false }]));
  });

  test("issue #10: paired devices can change commands and instructions, off by default, a switch that waits for Apply", async () => {
    const app = await openGateway({ gateway: SERVED });
    const row = within(section()).getByRole("group", { name: DEVICES_CHANGE_WORDS });
    const toggle = within(row).getByRole("switch");
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    expect(part("device-may")?.textContent).toBe(DEVICE_MAY_LINE);

    await userEvent.click(toggle);

    expect([toggle.getAttribute("aria-checked"), toggle.dataset["tone"]]).toEqual(["true", "staged"]);
    expect(remoteRequests(app).filter(({ type }) => type === "gateway.set")).toEqual([]);
    await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

    await waitFor(() => expect(remoteRequests(app).filter(({ type }) => type === "gateway.set")).toEqual([{ type: "gateway.set", req: expect.any(String), pairByItself: true, devicesChangeWhatRuns: true }]));
    await waitFor(() => expect(part("device-may")?.textContent).toBe(DEVICE_MAY_CHANGE_LINE));
  });

  test("issue #10: a remote tab reads the switch for paired devices and cannot change it", async () => {
    await openGateway({ role: "remote", gateway: { ...SERVED, devicesChangeWhatRuns: true } });
    expect(part("devices-change")?.textContent).toBe(`${DEVICES_CHANGE_WORDS}: on`);
    expect(within(section()).queryByRole("switch")).toBeNull();
  });

  test("on_windows_pair_by_itself_says_each_device_waits_for_pair", async () => {
    await openGateway({ gateway: { ...SERVED, channel: "loopback" } });
    expect(part("pair-by-itself-windows")?.textContent).toBe(WINDOWS_PAIR_LINE);
    // The setting stays (a Changed or Search link lands on it), but the line in its place says no device pairs by itself.
    expect(within(section()).getByRole("group", { name: "Pair by itself" })).toBeTruthy();
    expect(part("pair-by-itself-note")).toBeNull();
  });
});

describe("the paired devices", () => {
  test("a_device_paired_by_itself_says_so", async () => {
    const app = await openGateway({ gateway: { ...SERVED, devices: [{ ...PHONE, connected: true }, LAPTOP] } });
    expect([...section().querySelectorAll<HTMLElement>("[data-device]")].map((row) => row.dataset["device"])).toEqual(["Safari on iPhone", "Chrome on Windows"]);
    const itself = deviceRow("Safari on iPhone").querySelector<HTMLElement>("[data-part=paired-by]")!;
    const confirmed = deviceRow("Chrome on Windows").querySelector<HTMLElement>("[data-part=paired-by]")!;
    expect([itself.textContent, confirmed.textContent]).toEqual(["paired by itself", "confirmed by you"]);
    // Colour says who acted (board 0.1): green by itself, gold where the user confirmed.
    expect([getComputedStyle(itself).color, getComputedStyle(confirmed).color]).toEqual(["rgb(91, 227, 154)", "rgb(242, 184, 75)"]);
    expect(deviceRow("Safari on iPhone").querySelector("[data-part=connected-now]")?.textContent).toBe(" · connected now");
    const now = app.clock.now();
    expect(deviceRow("Chrome on Windows").querySelector("[data-part=device-times]")?.textContent).toBe(`paired ${historyTime(LAPTOP.pairedAt, now)} · last seen ${historyTime(LAPTOP.lastSeenAt, now)}`);
    expect(part("device-may")?.textContent).toBe(DEVICE_MAY_LINE);
  });

  test("revoke_of_a_device_paired_by_itself_says_it_pairs_again", async () => {
    const app = await openGateway({ gateway: { ...SERVED, devices: [PHONE, LAPTOP] } });
    await userEvent.click(within(deviceRow("Safari on iPhone")).getByRole("button", { name: "Revoke Safari on iPhone" }));
    const ask = screen.getByRole("dialog", { name: "Revoke Safari on iPhone?" });
    expect(ask.querySelector("[data-part=confirm-detail]")?.textContent).toBe(PAIRS_AGAIN_LINE);
    await userEvent.click(within(ask).getByRole("button", { name: "Cancel" }));

    // A device confirmed by the user pairs not again: no such line.
    await userEvent.click(within(deviceRow("Chrome on Windows")).getByRole("button", { name: "Revoke Chrome on Windows" }));
    const other = screen.getByRole("dialog", { name: "Revoke Chrome on Windows?" });
    expect(other.querySelector("[data-part=confirm-detail]")).toBeNull();
    await userEvent.click(within(other).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(remoteRequests(app).filter(({ type }) => type === "gateway.revoke")).toEqual([{ type: "gateway.revoke", req: expect.any(String), device: LAPTOP.id }]));
    await waitFor(() => expect(section().querySelector('[data-device="Chrome on Windows"]')).toBeNull());
  });

  test("with the switch off, REVOKE of a device paired by itself says nothing of pairing again", async () => {
    await openGateway({ gateway: { ...SERVED, pairByItself: false, devices: [PHONE] } });
    await userEvent.click(within(deviceRow("Safari on iPhone")).getByRole("button", { name: "Revoke Safari on iPhone" }));
    expect(screen.getByRole("dialog", { name: "Revoke Safari on iPhone?" }).querySelector("[data-part=confirm-detail]")).toBeNull();
  });

  test("a refused Revoke keeps its row and shows the engine's reason", async () => {
    const app = await openGateway({ gateway: { ...FOUND, devices: [LAPTOP] } });
    // After the read the section makes as it opens.
    await waitFor(() => expect(checkRequests(app)).toHaveLength(1));
    app.transport.failNext("not_found");
    await userEvent.click(within(deviceRow("Chrome on Windows")).getByRole("button", { name: "Revoke Chrome on Windows" }));
    await userEvent.click(within(screen.getByRole("dialog", { name: "Revoke Chrome on Windows?" })).getByRole("button", { name: "Revoke" }));
    await waitFor(() => expect(part("gateway-reasons")?.textContent).toBe("injected failure"));
    expect(deviceRow("Chrome on Windows")).toBeTruthy();
    expect(screen.getByTestId("banner").textContent).toBe("Revoke not sent: injected failure");
  });

  test("with no device it says so", async () => {
    await openGateway();
    expect(part("no-devices")?.textContent).toBe("No paired device");
  });
});

describe("the gateway's error", () => {
  test("is the section's banner", async () => {
    await openGateway({ gateway: { ...SERVED, listening: false, error: "no web root" } });
    expect(part("gateway-state")?.getAttribute("role")).toBe("alert");
    expect(part("gateway-state")?.textContent).toBe("The Remote HUD cannot start: no web root. Rebuild the app so the HUD's files are beside it.");
  });
});

describe("the Remote HUD section on a remote client", () => {
  test("a_remote_tab_shows_the_section_read_only_and_no_qr_code", async () => {
    const app = await openGateway({ role: "remote", gateway: { ...SERVED, tailscale: { ...SERVED.tailscale, login: null }, devices: [{ ...PHONE, connected: true }, LAPTOP] } });
    // Help's About (issue #6) reads, so a remote tab has it too.
    const controls = [...section().querySelectorAll("button:not([data-action=toggle-help]), input, a, [role=switch]")].filter((control) => control.closest("dialog") === section().closest("dialog"));
    expect(controls).toEqual([]);
    expect([part("read-only-tag")?.textContent, part("read-only")?.textContent]).toEqual([READ_ONLY_TAG, readOnlyLine("gateway")]);
    expect(part("remote-state")?.textContent).toBe("on");
    expect(part("address")?.textContent).toBe(ADDRESS);
    // No QR code, no code, and nothing asked: a remote device may not read another device's code (D4).
    expect([part("qr-code"), part("pair-code")]).toEqual([null, null]);
    expect(remoteRequests(app)).toEqual([]);
    expect(deviceRow("Safari on iPhone").querySelector("[data-part=paired-by]")?.textContent).toBe("paired by itself");
    expect(settingsDialog().textContent).not.toContain(LOGIN);
  });

  test("the desktop has no lock", async () => {
    await openGateway({ gateway: FOUND });
    expect(part("read-only")).toBeNull();
    expect(action("remote-on")).not.toBeNull();
  });
});
