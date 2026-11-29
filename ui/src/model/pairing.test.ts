import { describe, expect, test } from "vitest";
import { groupedCode, pairingCode, pairRefusalText, PAIRING_ALPHABET } from "./pairing";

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
    expect(pairRefusalText("expired")).toBe("That code has expired. Make a new one on the desktop.");
    expect(pairRefusalText("spent")).toBe("That code was used already. Make a new one on the desktop.");
    expect(pairRefusalText("too many tries")).toBe("Too many wrong codes. Make a new one on the desktop.");
  });

  test("a reason the HUD does not know is shown as the gateway sent it", () => {
    expect(pairRefusalText("busy")).toBe("Pairing refused: busy.");
    expect(pairRefusalText("")).toBe("Pairing refused.");
  });
});
