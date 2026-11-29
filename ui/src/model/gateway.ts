/**
 * Settings' Gateway (Remote Part B, spec §5.2 and §5.3): the toggle and port of the engine's
 * loopback listener, its state, pairing a device with a one-time code, and the paired devices.
 * The engine owns every rule; the HUD restates the ones a field checks before it sends (the port's
 * range, a device name's), so a typo costs no round trip. Pure: no DOM.
 */
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayPairResult } from "../protocol/generated/GatewayPairResult";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Tone } from "./types";

/** The engine's `DEFAULT_GATEWAY_PORT`, below Linux's ephemeral range (Ruling RB-13). */
export const DEFAULT_GATEWAY_PORT = 18765;

/** The lowest port the engine takes: below it the ports are the system's. */
const MIN_PORT = 1024;
const MAX_PORT = 65535;

/** What the port field says of a text that is no port the engine takes. */
export const PORT_RANGE = `Enter a port from ${MIN_PORT} to ${MAX_PORT}.`;

/** What the gateway's line says, and its tone: off is inactive, starting in progress, listening a success. */
export type GatewayState = { text: string; tone: Extract<Tone, "success" | "progress" | "inactive" | "danger"> };

/** The gateway's line: off, listening on its loopback port, starting, or why its last bind failed. */
export function gatewayState({ enabled, port, listening, error }: GatewayView): GatewayState {
  if (!enabled) {
    return { text: "no listener", tone: "inactive" };
  }
  if (error !== null) {
    return { text: error, tone: "danger" };
  }
  return listening ? { text: `listening on 127.0.0.1:${port}`, tone: "success" } : { text: "starting…", tone: "progress" };
}

/** The port a field's text names, or null when the engine would refuse it. */
export function portOf(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const port = Number(trimmed);
  return port >= MIN_PORT && port <= MAX_PORT ? port : null;
}

const MAX_NAME_CHARS = 64;
const CONTROL = /\p{Cc}/u;

/** What the name field says of a name the engine would refuse. */
const NAME_RULE = `A device name is 1 to ${MAX_NAME_CHARS} characters, not blank, with no control character.`;

/** Why the engine would refuse `name` as a device's (`DeviceName`: it lands in history lines), or null. */
export function deviceNameError(name: string): string | null {
  const chars = [...name].length;
  return name.trim() === "" || chars > MAX_NAME_CHARS || CONTROL.test(name) ? NAME_RULE : null;
}

/** A pairing code as the desktop shows it, in two groups of four: easier to read out and type. */
export function groupedCode(code: string): string {
  return `${code.slice(0, 4)} ${code.slice(4)}`;
}

/**
 * The time a code has left as "Good for m:ss · single use", or "expired" once it no longer pairs.
 * The tries it has left are the engine's alone (its reply does not carry them), so none is named.
 */
export function pairCountdown(expiresAt: string, now: number): string {
  const remainingMs = Date.parse(expiresAt) - now;
  if (!(remainingMs > 0)) {
    return "expired";
  }
  const seconds = Math.ceil(remainingMs / 1000);
  return `Good for ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} · single use`;
}

/** A `gateway.pair` reply's `result`, checked at the boundary: the generated `Reply` types it `unknown`. */
export function pairResultOf(result: unknown): GatewayPairResult {
  if (typeof result === "object" && result !== null) {
    const { code, expiresAt } = result as Record<string, unknown>;
    if (typeof code === "string" && typeof expiresAt === "string") {
      return { code, expiresAt };
    }
  }
  throw new Error("the engine's pairing code is malformed");
}

/**
 * A code the desktop holds: the name it is for, its expiry, the devices paired before it, and the
 * engine generation that issued it (the engine keeps its one pending code in memory only).
 */
export type IssuedCode = { name: string; expiresAt: string; before: ReadonlySet<string>; generation: number };

/**
 * Whether a device paired with `code`: one of its name the list did not hold when it was issued.
 * A name may be paired twice, so a device of that name from before the code is not it.
 */
export function pairedWith({ name, before }: IssuedCode, devices: readonly DeviceView[]): boolean {
  return devices.some((device) => device.name === name && !before.has(device.id));
}

/** Why a code no longer pairs: the gateway is off, the engine that held it restarted, a device paired with it, or it expired. */
export type PairingEnd = "off" | "restarted" | "paired" | "expired";

/**
 * Why `code` ended at `now` (ms) under engine `generation`, or null while it is live. Off (or no
 * snapshot yet) drops it: the listener that would take it is gone. A new engine never held it. A
 * device that paired with it ends it before its expiry is read, since it is single use. An expiry
 * that does not read is an expired code. Once ended it stays gone: the HUD drops the code.
 */
export function pairingEnd(code: IssuedCode, gateway: GatewayView | null, now: number, generation: number): PairingEnd | null {
  if (gateway === null || !gateway.enabled) {
    return "off";
  }
  if (code.generation !== generation) {
    return "restarted";
  }
  if (pairedWith(code, gateway.devices)) {
    return "paired";
  }
  return Date.parse(code.expiresAt) > now ? null : "expired";
}

/** What the step says once its code expired: why the name field is back, with no code in it. */
export function pairExpiredLine(name: string): string {
  return `The code for ${name} expired; pair again for a new one.`;
}

/** What shows in the code's place while New code is on its way: the engine replaces the code on receipt. */
export function pairReplacingLine(name: string): string {
  return `Getting a new code for "${name}"…`;
}

/** Whether Pair a device opens: only once the listener is up, so a code can be typed somewhere. */
export function mayPair({ enabled, listening, error }: GatewayView): boolean {
  return enabled && listening && error === null;
}

/** What Pair a device's line says while it does not open. */
export const PAIR_OPENS_LINE = "Pairing opens once the listener is up. Off keeps your devices; on again needs no new pairing.";

/** The pairing step's lead: where the code is typed, and that a new one replaces it. */
export const PAIR_LEAD = "Open this machine's tailnet address on the new device and type the code there. One code at a time: a new one replaces this one.";

/**
 * The staged toggle's line after its old value: what is true now (the gateway's state, `now`), which
 * holds until Apply. The mark says what Apply will do; this keeps the live state in sight.
 */
export function untilApply(now: string): string {
  return `${now} ${UNTIL_APPLY}`;
}

/** The words after the live state on a staged toggle's row. */
export const UNTIL_APPLY = "until Apply";

/** The toggle's line while the gateway's error is the section's banner. */
export const NOT_LISTENING = "not listening";

/** The toggle's default, named on its row while it is set here (on). */
export const DEFAULT_OFF = "default off";

/** The port row's line: the floor the engine takes, and while on what a new port does to the sockets. */
export function portNote({ enabled }: GatewayView): string {
  return enabled ? `${MIN_PORT} or higher · a new port closes every socket` : `${MIN_PORT} or higher`;
}

/** The set-up's second step: the command that serves the loopback port on the tailnet. */
export function setUpCommand(port: number): string {
  return `tailscale serve --bg ${port}`;
}

/** What to do about the gateway's error, by its known starts; an error not known here is shown as the engine wrote it. */
const ERROR_HELP: readonly { starts: string; help: string }[] = [
  { starts: "no web root", help: "Rebuild the app so the HUD's files are beside it." },
  { starts: "the web root ", help: "Rebuild the app so the HUD's files are beside it." },
  { starts: "cannot listen on ", help: "Another program may hold the port: choose another port and Apply." },
];

/** The Remote HUD section's banner: why the gateway cannot start and what to do, or the engine's own words. */
export function gatewayErrorLine(error: string): string {
  const known = ERROR_HELP.find(({ starts }) => error.startsWith(starts));
  return known === undefined ? error : `The Remote HUD cannot start: ${error}. ${known.help}`;
}

/** A device holds a socket now: never while the gateway does not listen, whatever a stale report says. */
export function connectedNow(device: DeviceView, gateway: GatewayView): boolean {
  return gateway.listening && device.connected;
}
