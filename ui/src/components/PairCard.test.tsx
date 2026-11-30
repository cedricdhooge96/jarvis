import { act, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { askEvidence, PAIR_CARD_HEAD, pairedByItselfLine } from "../model/pairing";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { PairingAskView } from "../protocol/generated/PairingAskView";
import type { Request } from "../protocol/generated/Request";
import { GATEWAY_OFF } from "../transport/fixture";
import { FIXED_NOW, mountApp, seedWith, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const at = (offsetMs: number) => new Date(FIXED_NOW + offsetMs).toISOString();

/** An ask made a minute before the HUD's clock, good for 9 more minutes. */
const ASK: PairingAskView = { id: "k1", name: "Safari on iPhone", askedAt: at(-60_000), expiresAt: at(9 * 60_000) };
const ASKED: GatewayView = { ...GATEWAY_OFF, enabled: true, listening: true, asks: [ASK] };

const card = () => document.querySelector<HTMLElement>("[data-part=pair-card]");
const answers = (app: Mounted) => app.transport.sent.filter((request: Request) => request.type === "gateway.answer");

async function mount(gateway: GatewayView, role: "desktop" | "remote" = "desktop"): Promise<Mounted> {
  const app = mountApp({ fixture: seedWith(), gateway, role });
  await waitFor(() => expect(document.querySelector<HTMLElement>("[data-hud]")?.dataset["state"]).toBeDefined());
  return app;
}

describe("the PAIR card (board 7.5)", () => {
  test("the_pair_card_shows_on_the_desktop_and_on_a_paired_device", async () => {
    for (const role of ["desktop", "remote"] as const) {
      await mount(ASKED, role);
      const shown = await waitFor(() => card()!);
      expect(within(shown).getByRole("heading", { name: "Safari on iPhone asks to pair." })).toBeVisible();
      expect(within(shown).getByText(PAIR_CARD_HEAD)).toBeVisible();
      expect(within(shown).getByText(askEvidence(ASK, FIXED_NOW))).toBeVisible();
      expect(within(shown).getByText("Ends in 9:00")).toBeVisible();
      expect(within(shown).getByRole("button", { name: "Pair" })).toBeEnabled();
      expect(within(shown).getByRole("button", { name: "Deny" })).toBeEnabled();
      // Above Needs you: before the first Question's card in the column.
      const question = document.querySelector("[data-testid^=question-]")!;
      expect(shown.compareDocumentPosition(question) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      // Gold, as a Question's card (board 7.5's `.card.k-q`): the user acts (board 0.1).
      expect(getComputedStyle(shown).borderTopColor).toBe(getComputedStyle(question).borderTopColor);
      unmountAll();
    }
  });

  test("pair_sends_gateway_answer_yes", async () => {
    const app = await mount(ASKED);
    const shown = await waitFor(() => card()!);
    app.transport.setReply("gateway.answer", { ok: true });
    await userEvent.click(within(shown).getByRole("button", { name: "Pair" }));
    await waitFor(() => expect(answers(app)).toEqual([expect.objectContaining({ type: "gateway.answer", ask: "k1", pair: true })]));
  });

  test("deny sends gateway.answer no; a refusal (an ask that ended) says so on the card", async () => {
    const app = await mount(ASKED);
    const shown = await waitFor(() => card()!);
    app.transport.setReply("gateway.answer", { ok: false, error: { code: "not_found", message: "no open pairing ask k1" } });
    await userEvent.click(within(shown).getByRole("button", { name: "Deny" }));
    await waitFor(() => expect(answers(app)).toEqual([expect.objectContaining({ ask: "k1", pair: false })]));
    await waitFor(() => expect(within(card()!).getByRole("alert").textContent).toMatch(/ended/));
  });

  test("the_pair_card_does_not_take_the_focus_from_a_field", async () => {
    const app = await mount(GATEWAY_OFF);
    const field = await waitFor(() => screen.getAllByRole("textbox")[0]!);
    await userEvent.click(field);
    await userEvent.keyboard("ab");
    expect(document.activeElement).toBe(field);

    act(() => app.transport.setGateway(ASKED));

    const shown = await waitFor(() => card()!);
    expect(document.activeElement).toBe(field);
    await userEvent.keyboard("c");
    expect((field as HTMLInputElement | HTMLTextAreaElement).value).toMatch(/abc$/);
    // Never modal: the HUD behind it stays usable, and a live region names it for a screen reader.
    expect(document.querySelector("dialog[open]")).toBeNull();
    // The live region holds the ask's title only, not the card and its ticking countdown.
    expect(shown.closest("[role=status]")).toBeNull();
    expect(document.querySelector("[data-part=pair-announce]")?.textContent).toBe("Safari on iPhone asks to pair.");
  });

  test("an_ended_ask_closes_its_card", async () => {
    const app = await mount({ ...ASKED, asks: [ASK, { ...ASK, id: "k2", name: "Chrome on Android" }] });
    await waitFor(() => expect(document.querySelectorAll("[data-part=pair-card]")).toHaveLength(2));

    // PAIR, DENY, a closed socket: the snapshot's ask goes.
    act(() => app.transport.setGateway({ ...ASKED, asks: [{ ...ASK, id: "k2", name: "Chrome on Android" }] }));
    await waitFor(() => expect(document.querySelectorAll("[data-part=pair-card]")).toHaveLength(1));
    expect(within(card()!).getByRole("heading").textContent).toBe("Chrome on Android asks to pair.");

    // Its 10 minutes: the card goes at its end, before any snapshot says so.
    act(() => app.clock.advance(9 * 60_000));
    await waitFor(() => expect(card()).toBeNull());
  });

  test("a_pair_by_itself_shows_its_line_on_the_desktop", async () => {
    const itself: DeviceView = { id: "00000000000000a1", name: "Safari on iPhone", pairedBy: "itself", pairedAt: at(-30_000), lastSeenAt: at(-30_000), connected: true };
    const byCode: DeviceView = { ...itself, id: "00000000000000b2", name: "Chrome on Windows", pairedBy: "code" };
    const app = await mount({ ...GATEWAY_OFF, enabled: true, listening: true, devices: [itself, byCode] });

    const line = await waitFor(() => document.querySelector<HTMLElement>("[data-part=paired-by-itself]")!);
    expect(line.textContent).toContain(pairedByItselfLine(itself));
    expect(line.textContent).not.toContain("Chrome on Windows");
    // No card comes for it (board 7.5).
    expect(card()).toBeNull();
    // It goes once a code's 10 minutes passed.
    act(() => app.clock.advance(10 * 60_000));
    await waitFor(() => expect(document.querySelector("[data-part=paired-by-itself]")).toBeNull());
    unmountAll();

    // The desktop's line (D15): a paired device, the phone that just paired among them, shows none.
    await mount({ ...GATEWAY_OFF, enabled: true, listening: true, devices: [itself] }, "remote");
    await waitFor(() => expect(document.querySelector("[data-part=question]")).not.toBeNull());
    expect(document.querySelector("[data-part=paired-by-itself]")).toBeNull();
  });
});
