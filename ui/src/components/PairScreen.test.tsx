import { act, cleanup, render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import {
  CONFIRM_NOTE,
  JOINING_LINE,
  PAGE_OUT_OF_DATE_TEXT,
  PAIR_TITLE,
  pairRefusalText,
  SCANNED_LINE,
  TYPE_THE_CODE_LINE,
  WAITING_LINE,
} from "../model/pairing";
import type { PairingPort, PairingView } from "../transport/web";
import { PairGate } from "./PairScreen";

afterEach(() => {
  cleanup();
});

/** A pairing port the test moves by hand, recording each code it was handed. */
function fakePairing(start: PairingView) {
  let view = start;
  const listeners = new Set<() => void>();
  const typed: string[] = [];
  const port: PairingPort = {
    pairingView: () => view,
    subscribePairing(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    pair(code) {
      typed.push(code);
    },
    pairScanned() {
      typed.push("scanned");
    },
    tryAgain() {
      typed.push("try again");
    },
  };
  return {
    port,
    typed,
    move(next: PairingView) {
      act(() => {
        view = next;
        for (const listener of listeners) {
          listener();
        }
      });
    },
  };
}

function mount(start: PairingView) {
  const pairing = fakePairing(start);
  const reloads = { count: 0 };
  render(
    <PairGate pairing={pairing.port} reload={() => (reloads.count += 1)} host="desk.tail-example.invalid">
      <p>the HUD</p>
    </PairGate>,
  );
  return { ...pairing, reloads };
}

describe("the pair screen of board 7.5", () => {
  test("while the tab tries to pair by itself it says so, and asks no code", () => {
    mount({ kind: "joining" });
    expect(screen.getByRole("heading", { name: PAIR_TITLE })).toBeVisible();
    expect(screen.getByRole("status").textContent).toBe(JOINING_LINE);
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("button")).toBeNull();
  });

  test("the code from the address: the board's title and lines, where Jarvis is, and Pair sends it", async () => {
    const pairing = mount({ kind: "scanned", sending: false, problem: null });
    expect(screen.getByRole("heading", { name: PAIR_TITLE })).toBeVisible();
    expect(screen.getByText(SCANNED_LINE)).toBeVisible();
    expect(screen.getByText(CONFIRM_NOTE)).toBeVisible();
    expect(screen.getByText("Jarvis on")).toBeVisible();
    expect(screen.getByText("desk.tail-example.invalid")).toBeVisible();
    // No field: the code came with the address, and it is never shown.
    expect(screen.queryByRole("textbox")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Pair" }));
    expect(pairing.typed).toEqual(["scanned"]);
  });

  test("with_no_fragment_the_code_field_shows", () => {
    mount({ kind: "pairing", sending: false, problem: null });
    expect(screen.getByRole("heading", { name: PAIR_TITLE })).toBeVisible();
    expect(screen.getByRole("textbox", { name: "Pairing code" })).toBeVisible();
    expect(screen.getByText(TYPE_THE_CODE_LINE)).toBeVisible();
  });

  test("asked_shows_waiting_for_pair_with_the_name", () => {
    const pairing = mount({ kind: "scanned", sending: true, problem: null });
    pairing.move({ kind: "asked", name: "Safari on iPhone" });
    expect(screen.getByRole("status").textContent).toBe(WAITING_LINE);
    expect(screen.getByText("Device")).toBeVisible();
    expect(screen.getByText("Safari on iPhone")).toBeVisible();
    expect(screen.queryByRole("button")).toBeNull();
  });

  test("denied_and_expired_offer_try_again", async () => {
    for (const reason of ["denied", "expired"]) {
      const pairing = mount({ kind: "ended", problem: pairRefusalText(reason) });
      expect(screen.getByRole("alert").textContent).toBe(pairRefusalText(reason));
      await userEvent.click(screen.getByRole("button", { name: "Try again" }));
      expect(pairing.typed).toEqual(["try again"]);
      cleanup();
    }
  });
});

describe("the pair screen", () => {
  test("a browser with no token asks for the code only, and Pair sends what was typed", async () => {
    const pairing = mount({ kind: "pairing", sending: false, problem: null });

    expect(screen.queryByText("the HUD")).toBeNull();
    expect(screen.getAllByRole("textbox")).toHaveLength(1);
    await userEvent.type(screen.getByRole("textbox", { name: "Pairing code" }), "7k3m qr9x");
    await userEvent.click(screen.getByRole("button", { name: "Pair" }));

    expect(pairing.typed).toEqual(["7k3m qr9x"]);
  });

  test("the code shows in its two groups as it is typed, as the desktop shows it", async () => {
    mount({ kind: "pairing", sending: false, problem: null });
    const field = screen.getByRole("textbox", { name: "Pairing code" });

    await userEvent.type(field, "7K3M");
    expect(field).toHaveValue("7K3M");
    await userEvent.type(field, "QR9X");
    expect(field).toHaveValue("7K3M QR9X");
    await userEvent.type(field, "{Backspace}{Backspace}{Backspace}{Backspace}");
    expect(field).toHaveValue("7K3M");
  });

  test("the field shows a code's shape, in the mono face and large, and takes it as a phone's keyboard types it", () => {
    mount({ kind: "pairing", sending: false, problem: null });
    const field = screen.getByRole("textbox", { name: "Pairing code" }) as HTMLInputElement;
    expect(field.placeholder).toBe("ABCD 2345");
    expect([field.getAttribute("autocapitalize"), field.getAttribute("autocorrect"), field.spellcheck]).toEqual(["characters", "off", false]);
    const style = getComputedStyle(field);
    expect(style.fontFamily).toMatch(/^"Share Tech Mono"/);
    expect(Number.parseFloat(style.fontSize)).toBe(24);
    expect(Number.parseFloat(style.letterSpacing)).toBeGreaterThan(0);
    expect(field.getBoundingClientRect().height).toBeGreaterThanOrEqual(48);
  });

  test("Enter in the field sends the code too", async () => {
    const pairing = mount({ kind: "pairing", sending: false, problem: null });
    await userEvent.type(screen.getByRole("textbox", { name: "Pairing code" }), "7K3MQR9X{Enter}");
    expect(pairing.typed).toEqual(["7K3M QR9X"]);
  });

  test("the gateway's refusal shows under the field, which keeps the code to fix", async () => {
    const pairing = mount({ kind: "pairing", sending: false, problem: null });
    const field = screen.getByRole("textbox", { name: "Pairing code" });
    await userEvent.type(field, "7K3MQR9X");

    pairing.move({ kind: "pairing", sending: false, problem: "That code has expired. Make a new one on the desktop." });

    expect(field).toHaveAccessibleDescription("That code has expired. Make a new one on the desktop.");
    expect(field).toHaveValue("7K3M QR9X");
    expect(field).toHaveAttribute("aria-invalid", "true");
  });

  test("while a code is on its way the button says so and takes no second press", () => {
    mount({ kind: "pairing", sending: true, problem: null });
    expect(screen.getByRole("button", { name: "Pairing…" })).toBeDisabled();
  });

  test("a pairing the gateway closed for another protocol says reload, with the HUD banner's Reload, and asks no code", async () => {
    const pairing = mount({ kind: "pairing", sending: true, problem: null });

    pairing.move({ kind: "out-of-date" });

    expect(screen.queryByText("the HUD")).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.getByRole("alert").textContent).toBe(PAGE_OUT_OF_DATE_TEXT);
    expect(document.querySelector("[data-hud-state]")?.getAttribute("data-hud-state")).toBe("out-of-date");
    await userEvent.click(screen.getByRole("button", { name: "Reload" }));
    expect(pairing.reloads.count).toBe(1);
    expect(pairing.typed).toEqual([]);
  });

  test("once paired the HUD shows; a forgotten token brings the pair screen back", () => {
    const pairing = mount({ kind: "pairing", sending: true, problem: null });

    pairing.move({ kind: "linked" });
    expect(screen.getByText("the HUD")).toBeVisible();
    expect(screen.queryByRole("textbox")).toBeNull();

    pairing.move({ kind: "pairing", sending: false, problem: "This browser is no longer paired." });
    expect(screen.queryByText("the HUD")).toBeNull();
    expect(screen.getByRole("textbox", { name: "Pairing code" })).toHaveAccessibleDescription("This browser is no longer paired.");
  });
});
