import { describe, expect, test } from "vitest";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { PairingAskView } from "../protocol/generated/PairingAskView";
import {
  askCountdown,
  askEvidence,
  askTitle,
  endsThePairing,
  groupedCode,
  newlyPairedByItself,
  pairCodeOfFragment,
  pairedByItselfLine,
  pairingCode,
  pairRefusalText,
  PAIRING_ALPHABET,
  shownAsks,
} from "./pairing";

describe("pairingCode", () => {
  test("a code of 8 letters of the alphabet is read in any case", () => {
    expect(pairingCode("7k3mqr9x")).toBe("7K3MQR9X");
    expect(pairingCode("7K3MQR9X")).toBe("7K3MQR9X");
  });

  test("spaces and dashes a person types between the letters are dropped", () => {
    expect(pairingCode("  7k3m-qr9x ")).toBe("7K3MQR9X");
    expect(pairingCode("7K3M QR9X")).toBe("7K3MQR9X");
    expect(pairingCode("7K3M-QR9X")).toBe("7K3MQR9X");
    expect(pairingCode("7K3M - QR9X")).toBe("7K3MQR9X");
  });

  test("the typed code shows in its two groups: a space after the fourth letter once a fifth is there", () => {
    expect(groupedCode("7K3")).toBe("7K3");
    expect(groupedCode("7K3M")).toBe("7K3M");
    expect(groupedCode("7K3MQ")).toBe("7K3M Q");
    expect(groupedCode("7k3mqr9x")).toBe("7k3m qr9x");
    expect(groupedCode("7K3M-QR9X")).toBe("7K3M QR9X");
    expect(groupedCode(" 7K 3M QR9X ")).toBe("7K3M QR9X");
  });

  test("a Backspace over the group's space takes it away for good: four letters have no space after them", () => {
    expect(groupedCode("7K3M ")).toBe("7K3M");
  });

  test("a code of another length is no code", () => {
    expect(pairingCode("7K3MQR9")).toBeNull();
    expect(pairingCode("7K3MQR9XA")).toBeNull();
    expect(pairingCode("")).toBeNull();
  });

  test("a letter outside the alphabet is no code, so a typo costs no try", () => {
    for (const letter of ["I", "L", "O", "U"]) {
      expect(PAIRING_ALPHABET.includes(letter)).toBe(false);
      expect(pairingCode(`7K3MQR9${letter}`)).toBeNull();
    }
  });
});

describe("pairRefusalText", () => {
  test("each refusal of the gateway reads in plain words", () => {
    expect(pairRefusalText("wrong")).toBe("That code is not the one the desktop shows. Check it and try again.");
    expect(pairRefusalText("expired")).toBe("This code ended. Make a new one in Settings, Remote HUD.");
    expect(pairRefusalText("spent")).toBe("That code was used already. Make a new one in Settings, Remote HUD.");
    expect(pairRefusalText("too many tries")).toBe("Too many wrong codes. Make a new one in Settings, Remote HUD.");
    expect(pairRefusalText("denied")).toBe("DENY was pressed for this device, on the desktop or on a paired device.");
    expect(pairRefusalText("busy")).toBe("Other devices wait to pair now. Try again in a few minutes.");
  });

  test("a reason the HUD does not know is shown as the gateway sent it", () => {
    expect(pairRefusalText("failed")).toBe("Pairing refused: failed.");
    expect(pairRefusalText("")).toBe("Pairing refused.");
  });

  test("only DENY and an ended code end the pairing: the screen offers Try again", () => {
    expect(endsThePairing("denied")).toBe(true);
    expect(endsThePairing("expired")).toBe(true);
    for (const reason of ["wrong", "spent", "too many tries", "busy", ""]) {
      expect(endsThePairing(reason)).toBe(false);
    }
  });
});

describe("pairCodeOfFragment", () => {
  test("the QR code's pair address holds the code after #pair=", () => {
    expect(pairCodeOfFragment("#pair=ABCD2345")).toBe("ABCD2345");
    expect(pairCodeOfFragment("#pair=abcd2345")).toBe("ABCD2345");
  });

  test("an address with no code, or with text that is no code, holds none", () => {
    expect(pairCodeOfFragment("")).toBeNull();
    expect(pairCodeOfFragment("#")).toBeNull();
    expect(pairCodeOfFragment("#pair=")).toBeNull();
    expect(pairCodeOfFragment("#pair=ABC")).toBeNull();
    expect(pairCodeOfFragment("#other=ABCD2345")).toBeNull();
  });
});

const NOW = Date.parse("2026-11-30T10:42:00Z");

function ask(id: string, askedAt: string, expiresAt: string): PairingAskView {
  return { id, name: `Safari on iPhone ${id}`, askedAt, expiresAt } as PairingAskView;
}

describe("the PAIR card", () => {
  test("only the asks that still wait show, oldest first", () => {
    const later = ask("a2", "2026-11-30T10:41:30Z", "2026-11-30T10:51:30Z");
    const first = ask("a1", "2026-11-30T10:41:00Z", "2026-11-30T10:51:00Z");
    const ended = ask("a0", "2026-11-30T10:30:00Z", "2026-11-30T10:40:00Z");
    expect(shownAsks([later, ended, first], NOW).map(({ id }) => id)).toEqual(["a1", "a2"]);
    expect(shownAsks([ask("a3", "2026-11-30T10:32:00Z", "2026-11-30T10:42:00Z")], NOW)).toEqual([]);
  });

  test("its title names the device; its evidence says where the code came from, and when", () => {
    const one = ask("a1", "2026-11-30T10:41:00Z", "2026-11-30T10:51:00Z");
    expect(askTitle(one)).toBe("Safari on iPhone a1 asks to pair.");
    expect(askEvidence(one, NOW)).toBe("It used the code from Settings, Remote HUD, 1 minute ago.");
    expect(askEvidence(one, Date.parse("2026-11-30T10:41:20Z"))).toBe("It used the code from Settings, Remote HUD, just now.");
    expect(askEvidence(one, Date.parse("2026-11-30T10:45:59Z"))).toBe("It used the code from Settings, Remote HUD, 4 minutes ago.");
  });

  test("its countdown runs to the ask's end", () => {
    const one = ask("a1", "2026-11-30T10:41:00Z", "2026-11-30T10:51:00Z");
    expect(askCountdown(one, NOW)).toBe("Ends in 9:00");
    expect(askCountdown(one, Date.parse("2026-11-30T10:50:59.200Z"))).toBe("Ends in 0:01");
    expect(askCountdown(one, Date.parse("2026-11-30T10:51:00Z"))).toBe("Ended");
  });
});

function device(name: string, pairedBy: "code" | "itself", pairedAt: string): DeviceView {
  return { id: name, name, pairedBy, pairedAt, lastSeenAt: pairedAt, connected: true } as DeviceView;
}

describe("a device that paired by itself", () => {
  test("shows its line on the desktop for the 10 minutes after it paired, newest first", () => {
    const devices = [
      device("Old phone", "itself", "2026-11-30T10:31:59Z"),
      device("Safari on iPhone", "itself", "2026-11-30T10:40:00Z"),
      device("Chrome on Android", "itself", "2026-11-30T10:41:00Z"),
      device("Firefox on Linux", "code", "2026-11-30T10:41:30Z"),
    ];
    expect(newlyPairedByItself(devices, NOW).map(({ name }) => name)).toEqual(["Chrome on Android", "Safari on iPhone"]);
    expect(pairedByItselfLine(devices[1]!)).toBe("Safari on iPhone paired by itself.");
  });
});
