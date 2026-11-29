/**
 * Pairing a browser with the gateway (Remote Part B, spec §5.3, Ruling RB-3): the browser types
 * the code the desktop shows (the device's name was given there), and the gateway answers with a
 * token or closes with its refusal's text. Pure: no DOM, no socket.
 */

/** The letters a pairing code is made of: the engine's `PAIRING_ALPHABET`. */
export const PAIRING_ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/** How many letters a pairing code has. */
export const PAIRING_CODE_LENGTH = 8;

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
  expired: "That code has expired. Make a new one on the desktop.",
  spent: "That code was used already. Make a new one on the desktop.",
  "too many tries": "Too many wrong codes. Make a new one on the desktop.",
};

/** A pairing the gateway refused (`4403`), its close reason in plain words. */
export function pairRefusalText(reason: string): string {
  if (Object.hasOwn(REFUSALS, reason)) {
    return REFUSALS[reason] ?? reason;
  }
  return reason === "" ? "Pairing refused." : `Pairing refused: ${reason}.`;
}
