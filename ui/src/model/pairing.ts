/**
 * Pairing a browser with the gateway (Remote Part B, spec §5.3, Ruling RB-3; user-flow P6, board 7.5): a tab with no
 * token first tries to pair by itself (`join`); when the gateway says `not by itself`, the code of the QR code's pair
 * address (`#pair=<code>`, D5) or a typed one goes, and the device waits for PAIR on the desktop or on a paired device
 * (a **Pairing ask**). This module holds the words of the pair screen and of the PAIR card, which asks show, and which
 * devices that paired by itself the desktop names. Pure: no DOM, no socket.
 */
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { PairingAskView } from "../protocol/generated/PairingAskView";
import { clockTime } from "./time";

/** The letters a pairing code is made of: the engine's `PAIRING_ALPHABET`. */
export const PAIRING_ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/** How many letters a pairing code has. */
export const PAIRING_CODE_LENGTH = 8;

/** How long a code and a pairing ask last (the engine's `PAIRING_TTL_MS`, D5). */
export const PAIRING_TTL_MS = 10 * 60 * 1000;

const SEPARATORS = /[\s-]+/g;

/**
 * The code a person typed, as the gateway reads it (upper case, with the spaces and dashes they
 * typed between letters dropped), or null when it cannot be a code: checked here, so a typo
 * costs none of the code's five tries.
 */
export function pairingCode(typed: string): string | null {
  const code = typed.replace(SEPARATORS, "").toUpperCase();
  if (code.length !== PAIRING_CODE_LENGTH || [...code].some((letter) => !PAIRING_ALPHABET.includes(letter))) {
    return null;
  }
  return code;
}

/**
 * The code of the QR code's pair address (`https://<desktop>/#pair=<code>`, D5): the fragment, which the browser never
 * sends to a server, read as `pairingCode` reads typing; null when the address holds none.
 */
export function pairCodeOfFragment(hash: string): string | null {
  const typed = new URLSearchParams(hash.replace(/^#/, "")).get("pair");
  return typed === null ? null : pairingCode(typed);
}

/** How many letters the first of a code's two groups has (`ABCD 2345`). */
const GROUP = PAIRING_CODE_LENGTH / 2;

/**
 * The typed text as the pair screen shows it: its letters in the code's two groups, the spaces
 * and dashes typed dropped and one space after the fourth letter, put there only once a fifth is
 * typed, so a Backspace over it takes it away. `pairingCode` reads it as it reads any typing.
 */
export function groupedCode(typed: string): string {
  const letters = typed.replace(SEPARATORS, "");
  return letters.length > GROUP ? `${letters.slice(0, GROUP)} ${letters.slice(GROUP)}` : letters;
}

/** The pair screen's title (board 7.5). */
export const PAIR_TITLE = "Pair this phone with Jarvis?";

/** Under the title, when the code came with the address (board 7.5; "computer" as the Remote HUD section says it). */
export const SCANNED_LINE = "You scanned the code on your computer. It works once, for 10 minutes.";

/** Under the title, when no code came with the address: the code field's note. */
export const TYPE_THE_CODE_LINE = "On the desktop, open Settings, then Remote HUD. Scan the QR code with this device, or type the code it shows.";

/** Under the Pair button (board 7.5). */
export const CONFIRM_NOTE = "Your computer asks you to confirm. Then this page opens the HUD.";

/** While the tab tries to pair by itself, before any code goes. */
export const JOINING_LINE = "Looking for your Tailscale…";

/** While the ask waits for PAIR (D4: the desktop, or a device that is already paired). */
export const WAITING_LINE = "Waiting for PAIR on your desktop or another paired device.";

/** What the pair screen says when the typed text is no code. */
export const NOT_A_CODE = `A code is ${PAIRING_CODE_LENGTH} letters and digits, as the desktop shows it.`;

/** What the pair screen says after the gateway forgot this browser's token (`4401`). */
export const TOKEN_FORGOTTEN = "This browser is no longer paired. Make a new code on the desktop and type it here.";

/** What a remote tab says when the engine speaks another protocol (`4400`): on the engine banner, and on the pair screen. */
export const PAGE_OUT_OF_DATE_TEXT = "This page is older than Jarvis on the desktop: reload it.";

/** What the pair screen says when the pairing's connection ended with no answer. */
export const PAIRING_UNANSWERED = "Jarvis did not answer. Check the connection and try again.";

const REFUSALS: Readonly<Record<string, string>> = {
  wrong: "That code is not the one the desktop shows. Check it and try again.",
  expired: "This code ended. Make a new one in Settings, Remote HUD.",
  spent: "That code was used already. Make a new one in Settings, Remote HUD.",
  "too many tries": "Too many wrong codes. Make a new one in Settings, Remote HUD.",
  denied: "DENY was pressed for this device, on the desktop or on a paired device.",
  busy: "Other devices wait to pair now. Try again in a few minutes.",
};

/** A pairing the gateway refused (`4403`), its close reason in plain words. */
export function pairRefusalText(reason: string): string {
  if (Object.hasOwn(REFUSALS, reason)) {
    return REFUSALS[reason] ?? reason;
  }
  return reason === "" ? "Pairing refused." : `Pairing refused: ${reason}.`;
}

/** The refusals that end a pairing (DENY, a code past its 10 minutes): the screen says so and offers Try again. */
const ENDINGS: ReadonlySet<string> = new Set(["denied", "expired"]);

/** Whether a `4403` reason ends the pairing (Try again), rather than asking for the code again. */
export function endsThePairing(reason: string): boolean {
  return ENDINGS.has(reason);
}

/** The asks a PAIR card shows (D15): those that still wait at `now`, oldest first. */
export function shownAsks(asks: readonly PairingAskView[], now: number): PairingAskView[] {
  return asks.filter((ask) => Date.parse(ask.expiresAt) > now).toSorted((left, right) => Date.parse(left.askedAt) - Date.parse(right.askedAt));
}

/** What the PAIR card says when the engine answers PAIR or DENY `not_found`: the ask ended before the answer came. */
export const ASK_ENDED = "This ask ended before your answer came. The device must scan a new code.";

/** The PAIR card's head (board 7.5). */
export const PAIR_CARD_HEAD = "Pair · a new device";

/** The head's time: "Asked 10:41". */
export function askedTime(ask: PairingAskView): string {
  return `Asked ${clockTime(ask.askedAt)}`;
}

/** The PAIR card's title: "Safari on iPhone asks to pair." */
export function askTitle(ask: PairingAskView): string {
  return `${ask.name} asks to pair.`;
}

/** Why the card asks: "It used the code from Settings, Remote HUD, 1 minute ago." */
export function askEvidence(ask: PairingAskView, now: number): string {
  const minutes = Math.floor((now - Date.parse(ask.askedAt)) / 60_000);
  const when = minutes < 1 ? "just now" : minutes === 1 ? "1 minute ago" : `${minutes} minutes ago`;
  return `It used the code from Settings, Remote HUD, ${when}.`;
}

/** The time the ask has left: "Ends in 9:00", "Ended" once it no longer waits. */
export function askCountdown(ask: PairingAskView, now: number): string {
  const remainingMs = Date.parse(ask.expiresAt) - now;
  if (!(remainingMs > 0)) {
    return "Ended";
  }
  const seconds = Math.ceil(remainingMs / 1000);
  return `Ends in ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/**
 * The devices that paired by itself in the last 10 minutes (D15, board 7.5: no card comes for them, so the desktop
 * names each one for as long as a code lasts), newest first. The wire carries no event for it: `pairedBy` and
 * `pairedAt` are the facts.
 */
export function newlyPairedByItself(devices: readonly DeviceView[], now: number): DeviceView[] {
  return devices
    .filter((device) => device.pairedBy === "itself" && now - Date.parse(device.pairedAt) < PAIRING_TTL_MS)
    .toSorted((left, right) => Date.parse(right.pairedAt) - Date.parse(left.pairedAt));
}

/** The line of a device that paired by itself: "Safari on iPhone paired by itself." */
export function pairedByItselfLine(device: DeviceView): string {
  return `${device.name} paired by itself.`;
}
