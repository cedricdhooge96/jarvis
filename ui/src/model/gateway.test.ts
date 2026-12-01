import { describe, expect, test } from "vitest";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayView } from "../protocol/generated/GatewayView";
import {
  connectedNow,
  gatewayErrorLine,
  gatewayState,
  groupedCode,
  NO_TAILSCALE_LINE,
  pairByItselfWords,
  pairCountdown,
  pairedByWords,
  pairingEnd,
  pairResultOf,
  remoteAction,
  remoteActions,
  remoteStage,
  TAILSCALE_DOWNLOAD,
  tailscaleLine,
} from "./gateway";

const OFF: GatewayView = { enabled: false, port: 18765, listening: false, error: null, pairByItself: true, devicesChangeWhatRuns: false, changes: [], channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] };
const RUNNING: GatewayView = { ...OFF, tailscale: { ...OFF.tailscale, state: { kind: "running" } } };
const ADDRESS = "https://desk.tail-example.invalid";

const PHONE: DeviceView = { id: "a1b2c3d4e5f60718", name: "Safari on iPhone", pairedBy: "code", pairedAt: "2026-11-09T10:00:00Z", lastSeenAt: "2026-11-09T10:05:00Z", connected: false };

describe("the gateway's state line", () => {
  test("off, listening on the loopback port, waiting for the listener, or why it failed", () => {
    expect(gatewayState(OFF)).toEqual({ text: "no listener", tone: "inactive" });
    expect(gatewayState({ ...OFF, enabled: true, listening: true })).toEqual({ text: "listening on 127.0.0.1:18765", tone: "success" });
    expect(gatewayState({ ...OFF, enabled: true })).toEqual({ text: "starting…", tone: "progress" });
    expect(gatewayState({ ...OFF, enabled: true, error: "no web root" })).toEqual({ text: "no web root", tone: "danger" });
  });
});

describe("Tailscale's line and the switch's action", () => {
  test("no Tailscale says what it is for and links to the download; no action", () => {
    expect(tailscaleLine(OFF)).toEqual({ text: NO_TAILSCALE_LINE, tone: "attention", chip: null, link: { href: TAILSCALE_DOWNLOAD, words: "Get Tailscale" } });
    expect(TAILSCALE_DOWNLOAD).toBe("https://tailscale.com/download");
    expect(remoteAction(OFF)).toBeNull();
  });

  test("stopped and signed out say what to do in Tailscale, with its sign-in address when it printed one", () => {
    expect(tailscaleLine({ ...OFF, tailscale: { ...OFF.tailscale, state: { kind: "stopped" } } })).toMatchObject({ tone: "attention", link: null });
    const login = "https://login.tail-example.invalid/a/1";
    expect(tailscaleLine({ ...OFF, tailscale: { ...OFF.tailscale, state: { kind: "needsLogin", url: login } } }).link).toEqual({ href: login, words: "Sign in to Tailscale" });
    expect(tailscaleLine({ ...OFF, tailscale: { ...OFF.tailscale, state: { kind: "needsLogin", url: null } } }).link).toBeNull();
    expect(remoteAction({ ...OFF, tailscale: { ...OFF.tailscale, state: { kind: "stopped" } } })).toBeNull();
  });

  test("found Tailscale offers TURN ON; on is TURN OFF whatever Tailscale says", () => {
    expect(tailscaleLine(RUNNING)).toMatchObject({ text: "Tailscale found on this computer", tone: "success", chip: "Found" });
    expect(remoteAction(RUNNING)).toBe("remote.on");
    // A P5 store opens on with Tailscale missing: the user can still turn it off.
    expect(remoteAction({ ...OFF, enabled: true })).toBe("remote.off");
    expect(remoteAction({ ...RUNNING, enabled: true })).toBe("remote.off");
  });

  // Final review I4: a v0.3.0 store on, with Jarvis's old loopback handler, reads serve `off` on a Mac. TURN ON WITH
  // TAILSCALE shows beside TURN OFF, so the user can serve the socket without turning the Remote HUD off first.
  test("on with Tailscale running and serve off offers TURN ON WITH TAILSCALE beside TURN OFF", () => {
    expect(remoteActions({ ...RUNNING, enabled: true })).toEqual(["remote.on", "remote.off"]);
    expect(remoteActions(RUNNING)).toEqual(["remote.on"]);
    expect(remoteActions(OFF)).toEqual([]);
    // On with no Tailscale running, or with serve on, starting or failed: TURN OFF only.
    expect(remoteActions({ ...OFF, enabled: true })).toEqual(["remote.off"]);
    for (const serve of [{ kind: "on", url: ADDRESS }, { kind: "starting" }, { kind: "failed", reason: "no", link: null, command: null }] as const) {
      expect(remoteActions({ ...RUNNING, enabled: true, tailscale: { ...RUNNING.tailscale, serve } })).toEqual(["remote.off"]);
    }
  });

  test("the stage follows the listener first, then Jarvis's serve handler", () => {
    expect(remoteStage(RUNNING)).toEqual({ kind: "off" });
    expect(remoteStage({ ...OFF, enabled: true })).toEqual({ kind: "listening" });
    const on = (serve: GatewayView["tailscale"]["serve"]): GatewayView => ({ ...RUNNING, enabled: true, tailscale: { ...RUNNING.tailscale, serve } });
    expect(remoteStage(on({ kind: "starting" }))).toEqual({ kind: "starting" });
    expect(remoteStage(on({ kind: "on", url: ADDRESS }))).toEqual({ kind: "on", url: ADDRESS });
    const failed = { kind: "failed", reason: "Serve is not enabled on your tailnet.", link: "https://login.tail-example.invalid/f/serve", command: null } as const;
    expect(remoteStage(on(failed))).toEqual(failed);
    // A serve handler while the listener is off reads off: the listener decides.
    expect(remoteStage({ ...RUNNING, tailscale: { ...RUNNING.tailscale, serve: { kind: "on", url: ADDRESS } } })).toEqual({ kind: "off" });
  });
});

describe("a pairing code", () => {
  test("shows in two groups of four", () => {
    expect(groupedCode("ABCD2345")).toBe("ABCD 2345");
  });

  test("counts down ten minutes from its expiry to expired, single use", () => {
    const expiresAt = "2026-11-09T10:10:00.000Z";
    const at = (iso: string) => Date.parse(iso);
    expect(pairCountdown(expiresAt, at("2026-11-09T10:00:00Z"))).toBe("Good for 10:00 · single use");
    expect(pairCountdown(expiresAt, at("2026-11-09T10:09:00.400Z"))).toBe("Good for 1:00 · single use");
    expect(pairCountdown(expiresAt, at("2026-11-09T10:09:59Z"))).toBe("Good for 0:01 · single use");
    expect(pairCountdown(expiresAt, at("2026-11-09T10:10:00Z"))).toBe("expired");
  });

  test("the reply's result is checked at the boundary", () => {
    expect(pairResultOf({ code: "ABCD2345", expiresAt: "2026-11-09T10:10:00Z", url: null })).toEqual({ code: "ABCD2345", expiresAt: "2026-11-09T10:10:00Z", url: null });
    const url = `${ADDRESS}/#pair=ABCD2345`;
    expect(pairResultOf({ code: "ABCD2345", expiresAt: "2026-11-09T10:10:00Z", url })).toEqual({ code: "ABCD2345", expiresAt: "2026-11-09T10:10:00Z", url });
    expect(() => pairResultOf({ code: 12 })).toThrow("the engine's pairing code is malformed");
    expect(() => pairResultOf({ code: "ABCD2345", expiresAt: "2026-11-09T10:10:00Z", url: 7 })).toThrow("the engine's pairing code is malformed");
    expect(() => pairResultOf(null)).toThrow("the engine's pairing code is malformed");
  });
});

describe("a pairing code that ends", () => {
  const SERVED: GatewayView = { ...RUNNING, enabled: true, listening: true, tailscale: { ...RUNNING.tailscale, serve: { kind: "on", url: ADDRESS } }, devices: [PHONE] };
  const ISSUED = { expiresAt: "2026-11-09T10:10:00Z", before: new Set([PHONE.id]), generation: 1 };
  const now = Date.parse("2026-11-09T10:01:00Z");
  const PIXEL: DeviceView = { ...PHONE, id: "00000000000000c3", name: "Chrome on Android" };

  test("says why it ended: no longer served, the engine restarted, a device paired with a code since, or its expiry", () => {
    expect(pairingEnd(ISSUED, SERVED, now, 1)).toBeNull();
    expect(pairingEnd(ISSUED, { ...SERVED, enabled: false }, now, 1)).toBe("off");
    expect(pairingEnd(ISSUED, { ...SERVED, tailscale: { ...SERVED.tailscale, serve: { kind: "starting" } } }, now, 1)).toBe("off");
    expect(pairingEnd(ISSUED, null, now, 1)).toBe("off");
    expect(pairingEnd(ISSUED, SERVED, now, 2)).toBe("restarted");
    expect(pairingEnd(ISSUED, { ...SERVED, devices: [PHONE, PIXEL] }, now, 1)).toBe("paired");
    expect(pairingEnd(ISSUED, SERVED, Date.parse("2026-11-09T10:10:00Z"), 1)).toBe("expired");
  });

  test("a device that paired by itself meanwhile spent no code", () => {
    expect(pairingEnd(ISSUED, { ...SERVED, devices: [PHONE, { ...PIXEL, pairedBy: "itself" }] }, now, 1)).toBeNull();
  });
});

describe("the devices and pairing by itself", () => {
  test("a device says how it paired: by itself in green, confirmed by you in gold", () => {
    expect(pairedByWords({ ...PHONE, pairedBy: "itself" })).toEqual({ words: "paired by itself", tone: "success" });
    expect(pairedByWords(PHONE)).toEqual({ words: "confirmed by you", tone: "attention" });
  });

  test("pair by itself names the desktop's login, or the user when the snapshot has none", () => {
    expect(pairByItselfWords("user@example.invalid")).toBe("Devices on your Tailscale, signed in as user@example.invalid: pair by themselves");
    expect(pairByItselfWords(null)).toBe("Devices on your Tailscale, signed in as the same user as this computer: pair by themselves");
  });
});

describe("the gateway's error, said as what to do", () => {
  test("a known error says what to do; another one is shown as the engine wrote it", () => {
    expect(gatewayErrorLine("no web root")).toBe("The Remote HUD cannot start: no web root. Rebuild the app so the HUD's files are beside it.");
    expect(gatewayErrorLine("cannot listen on 127.0.0.1:18765: Address already in use (os error 98)")).toBe(
      "The Remote HUD cannot start: cannot listen on 127.0.0.1:18765: Address already in use (os error 98). Another program may hold the port: stop it, then turn the Remote HUD off and on.",
    );
    expect(gatewayErrorLine("something new")).toBe("something new");
  });

  test("no device is connected now while the gateway does not listen", () => {
    const device: DeviceView = { ...PHONE, connected: true };
    expect(connectedNow(device, { ...OFF, enabled: true, listening: true, devices: [device] })).toBe(true);
    expect(connectedNow(device, { ...OFF, enabled: true, error: "no web root", devices: [device] })).toBe(false);
  });
});
