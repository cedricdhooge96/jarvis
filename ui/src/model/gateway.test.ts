import { describe, expect, test } from "vitest";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayView } from "../protocol/generated/GatewayView";
import {
  connectedNow,
  DEFAULT_GATEWAY_PORT,
  deviceNameError,
  gatewayErrorLine,
  gatewayState,
  groupedCode,
  mayPair,
  pairCountdown,
  pairedWith,
  pairingEnd,
  pairResultOf,
  portNote,
  portOf,
  PORT_RANGE,
  setUpCommand,
  untilApply,
} from "./gateway";

const OFF: GatewayView = { enabled: false, port: 18765, listening: false, error: null, devices: [] };

const PHONE: DeviceView = { id: "a1b2c3d4e5f60718", name: "Phone", pairedAt: "2026-11-09T10:00:00Z", lastSeenAt: "2026-11-09T10:05:00Z", connected: false };

describe("the gateway's state line", () => {
  test("off, listening on the loopback port, waiting for the listener, or why it failed", () => {
    expect(gatewayState(OFF)).toEqual({ text: "no listener", tone: "inactive" });
    expect(gatewayState({ ...OFF, enabled: true, listening: true })).toEqual({ text: "listening on 127.0.0.1:18765", tone: "success" });
    expect(gatewayState({ ...OFF, enabled: true })).toEqual({ text: "starting…", tone: "progress" });
    expect(gatewayState({ ...OFF, enabled: true, port: 18800, error: "Address already in use (os error 98)" })).toEqual({
      text: "Address already in use (os error 98)",
      tone: "danger",
    });
  });
});

describe("the port field", () => {
  test("takes a whole port from 1024 to 65535, the engine's default 18765", () => {
    expect(DEFAULT_GATEWAY_PORT).toBe(18765);
    expect(portOf("18765")).toBe(18765);
    expect(portOf(" 1024 ")).toBe(1024);
    expect(portOf("65535")).toBe(65535);
  });

  test("refuses a system port, a port past 65535, a fraction and words", () => {
    for (const text of ["1023", "80", "65536", "18765.5", "", "port", "1e4", "-18765"]) {
      expect([text, portOf(text)]).toEqual([text, null]);
    }
    expect(PORT_RANGE).toBe("Enter a port from 1024 to 65535.");
  });
});

describe("a device's name", () => {
  test("is 1 to 64 characters, not blank, with no control character, as the engine's DeviceName", () => {
    expect(deviceNameError("Phone")).toBeNull();
    expect(deviceNameError("x".repeat(64))).toBeNull();
    expect(deviceNameError("📱 phone")).toBeNull();
    for (const name of ["", "   ", "x".repeat(65), "pho\nne", "tab\u0007"]) {
      expect([name, deviceNameError(name)]).toEqual([name, "A device name is 1 to 64 characters, not blank, with no control character."]);
    }
  });
});

describe("a pairing code", () => {
  test("shows in two groups of four", () => {
    expect(groupedCode("ABCD2345")).toBe("ABCD 2345");
  });

  test("counts down from its expiry to expired, single use", () => {
    const expiresAt = "2026-11-09T10:05:00.000Z";
    const at = (iso: string) => Date.parse(iso);
    expect(pairCountdown(expiresAt, at("2026-11-09T10:00:00Z"))).toBe("Good for 5:00 · single use");
    expect(pairCountdown(expiresAt, at("2026-11-09T10:04:00.400Z"))).toBe("Good for 1:00 · single use");
    expect(pairCountdown(expiresAt, at("2026-11-09T10:04:59Z"))).toBe("Good for 0:01 · single use");
    expect(pairCountdown(expiresAt, at("2026-11-09T10:05:00Z"))).toBe("expired");
    expect(pairCountdown(expiresAt, at("2026-11-09T11:00:00Z"))).toBe("expired");
  });

  test("the reply's result is checked at the boundary", () => {
    expect(pairResultOf({ code: "ABCD2345", expiresAt: "2026-11-09T10:05:00Z" })).toEqual({ code: "ABCD2345", expiresAt: "2026-11-09T10:05:00Z" });
    expect(() => pairResultOf({ code: 12 })).toThrow("the engine's pairing code is malformed");
    expect(() => pairResultOf(null)).toThrow("the engine's pairing code is malformed");
  });
});

describe("a pairing code that ends", () => {
  const ISSUED = { name: "Pixel 9", expiresAt: "2026-11-09T10:05:00Z", before: new Set([PHONE.id]), generation: 1 };
  const ON: GatewayView = { ...OFF, enabled: true, listening: true, devices: [PHONE] };
  const now = Date.parse("2026-11-09T10:01:00Z");
  const PIXEL: DeviceView = { ...PHONE, id: "00000000000000c3", name: "Pixel 9" };

  test("says why it ended: the gateway off, the engine restarted, a device paired with it, or its expiry", () => {
    expect(pairingEnd(ISSUED, ON, now, 1)).toBeNull();
    expect(pairingEnd(ISSUED, { ...ON, enabled: false }, now, 1)).toBe("off");
    expect(pairingEnd(ISSUED, null, now, 1)).toBe("off");
    expect(pairingEnd(ISSUED, ON, now, 2)).toBe("restarted");
    expect(pairingEnd(ISSUED, { ...ON, devices: [PHONE, PIXEL] }, now, 1)).toBe("paired");
    expect(pairingEnd(ISSUED, ON, Date.parse("2026-11-09T10:05:00Z"), 1)).toBe("expired");
    // A pairing that took is what the user sees, even past the expiry.
    expect(pairingEnd(ISSUED, { ...ON, devices: [PHONE, PIXEL] }, Date.parse("2026-11-09T10:06:00Z"), 1)).toBe("paired");
  });

  test("ends once a device of its name paired after it was issued; one of that name before it is not it", () => {
    expect(pairedWith(ISSUED, [PHONE, PIXEL])).toBe(true);
    expect(pairingEnd(ISSUED, { ...ON, devices: [PHONE, PIXEL] }, now, 1)).toBe("paired");
    const again = { ...ISSUED, before: new Set([PHONE.id, PIXEL.id]) };
    expect(pairedWith(again, [PHONE, PIXEL])).toBe(false);
    expect(pairingEnd(again, { ...ON, devices: [PHONE, PIXEL] }, now, 1)).toBeNull();
  });
});

describe("the Remote HUD's rows and steps", () => {
  const ON: GatewayView = { ...OFF, enabled: true, listening: true };

  test("Pair a device opens once the listener is up", () => {
    expect(mayPair(ON)).toBe(true);
    expect(mayPair(OFF)).toBe(false);
    expect(mayPair({ ...ON, listening: false })).toBe(false);
    expect(mayPair({ ...ON, listening: false, error: "no web root" })).toBe(false);
  });

  test("the toggle staged keeps saying what holds now, until Apply", () => {
    expect(untilApply("no listener")).toBe("no listener until Apply");
    expect(untilApply("starting…")).toBe("starting… until Apply");
  });

  test("the port's line: its floor, and while on what a new one does", () => {
    expect(portNote(ON)).toBe("1024 or higher · a new port closes every socket");
    expect(portNote(OFF)).toBe("1024 or higher");
  });

  test("the set-up's command serves the port on the tailnet", () => {
    expect(setUpCommand(18800)).toBe("tailscale serve --bg 18800");
  });
});

describe("the gateway's error, said as what to do", () => {
  test("a known error says what to do; another one is shown as the engine wrote it", () => {
    expect(gatewayErrorLine("no web root")).toBe("The Remote HUD cannot start: no web root. Rebuild the app so the HUD's files are beside it.");
    expect(gatewayErrorLine("the web root /opt/jarvis/web: No such file or directory (os error 2)")).toBe(
      "The Remote HUD cannot start: the web root /opt/jarvis/web: No such file or directory (os error 2). Rebuild the app so the HUD's files are beside it.",
    );
    expect(gatewayErrorLine("cannot listen on 127.0.0.1:18765: Address already in use (os error 98)")).toBe(
      "The Remote HUD cannot start: cannot listen on 127.0.0.1:18765: Address already in use (os error 98). Another program may hold the port: choose another port and Apply.",
    );
    expect(gatewayErrorLine("something new")).toBe("something new");
  });

  test("no device is connected now while the gateway does not listen", () => {
    const device = { id: "a1", name: "Phone", pairedAt: "2026-10-28T09:00:00Z", lastSeenAt: "2026-10-28T09:40:00Z", connected: true };
    expect(connectedNow(device, { enabled: true, port: 18765, listening: true, error: null, devices: [device] })).toBe(true);
    expect(connectedNow(device, { enabled: true, port: 18765, listening: false, error: "no web root", devices: [device] })).toBe(false);
  });
});
