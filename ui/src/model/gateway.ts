/**
 * Settings' Remote HUD (user-flow P6, board 7.4; spec §5.7): what the section says of the desktop's Tailscale, the
 * switch's action (TURN ON WITH TAILSCALE sends `remote.on`, TURN OFF `remote.off`, D7), the served address and the
 * one-time QR code's pairing code (D5), the "pair by itself" lines (D2, D3) and the paired devices' words (D18,
 * Ruling P6-R4). The engine owns every rule: Tailscale's state, the serve handler, the code and its address are its
 * live facts and replies, read here and never built (the QR code holds the engine's `url`, never one made from the
 * DNS name). Two axes vary apart: the listener (`enabled`, `listening`, `error`) and Tailscale (`tailscale.state`,
 * `serve`); a P5 store opens on with Tailscale missing, and TURN OFF still shows. Pure: no DOM.
 */
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayPairResult } from "../protocol/generated/GatewayPairResult";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Tone } from "./types";

/** D12: what the section says with no Tailscale on this computer, and where GET TAILSCALE goes. */
export const NO_TAILSCALE_LINE =
  "The Remote HUD works through Tailscale, a private network between your own devices. Install Tailscale on this computer and on your phone, then come back.";
export const TAILSCALE_DOWNLOAD = "https://tailscale.com/download";

/** D2: the line in place of "pair by itself" where Tailscale's requests come over the loopback port (Windows, WSL). */
export const WINDOWS_PAIR_LINE = "On Windows, Jarvis cannot tell Tailscale's requests from another program's. A new device waits for PAIR.";

/** Board 7.4: where pairing by itself holds, under its switch. */
export const PAIR_BY_ITSELF_NOTE = "Pairs by itself only where Tailscale alone can reach Jarvis. Else you confirm.";

/** D18: REVOKE of a device paired by itself while the switch is on. */
export const PAIRS_AGAIN_LINE = "This device pairs again by itself while Pair by itself is on. Remove it from your Tailscale to keep it out.";

/** Board 7.4's last line: what a paired device may do (§10 rule 7, D4). */
export const DEVICE_MAY_LINE =
  "A paired device may answer cards, allow or deny, message an agent and pause. It may not change machines or permission lists, or raise model limits.";

/** Issue #10: the same with the desktop's switch on: a paired device changes commands and instructions too. */
export const DEVICE_MAY_CHANGE_LINE =
  "A paired device may answer cards, allow, always allow or deny, message an agent and pause, and change a repository's commands, permissions and flow instructions and My defaults. It may not change machines, usage limits or pairing.";

/** The switch's name (issue #10, `gateway.set`'s `devicesChangeWhatRuns`). */
export const DEVICES_CHANGE_WORDS = "Paired devices can change commands and instructions";

/** What a paired device may do, as the desktop's switch for what runs says (issue #10). */
export function deviceMayLine(gateway: Pick<GatewayView, "devicesChangeWhatRuns">): string {
  return gateway.devicesChangeWhatRuns ? DEVICE_MAY_CHANGE_LINE : DEVICE_MAY_LINE;
}

/** Board 7.4: under the QR code, what it is for and how long it works (D5). */
export const QR_LINE = "Scan the code with the phone. It works once, for 10 minutes.";

/** Board 7.4: under TURN ON WITH TAILSCALE, what it does. */
export const TURN_ON_LINE = "Jarvis runs the serve command itself.";

/** The words "pair by itself" goes by (the board's checkbox), with the desktop's login when the snapshot has it (D9). */
export function pairByItselfWords(login: string | null): string {
  return `Devices on your Tailscale, signed in as ${login ?? "the same user as this computer"}: pair by themselves`;
}

/** A paired device's chip: how it paired (board 7.4, Ruling P6-R4), green by itself, gold where the user confirmed. */
export function pairedByWords({ pairedBy }: DeviceView): { words: string; tone: Extract<Tone, "success" | "attention"> } {
  return pairedBy === "itself" ? { words: "paired by itself", tone: "success" } : { words: "confirmed by you", tone: "attention" };
}

/** What the section says of the desktop's Tailscale: its words, its tone, and a link to act on (D12, D14). */
export type TailscaleLine = {
  text: string;
  tone: Extract<Tone, "success" | "attention">;
  /** The chip beside a found Tailscale; none otherwise. */
  chip: string | null;
  link: { href: string; words: string } | null;
};

/**
 * Tailscale's line by its state: missing is D12's sentence with GET TAILSCALE; stopped and signed out say what to do
 * there (D14 gives the state, not the words: these are the HUD's own), with Tailscale's sign-in address when it printed
 * one; running is found. Jarvis runs no `tailscale up` or `login` (D8): the user acts in Tailscale.
 */
export function tailscaleLine({ tailscale }: GatewayView): TailscaleLine {
  switch (tailscale.state.kind) {
    case "missing":
      return { text: NO_TAILSCALE_LINE, tone: "attention", chip: null, link: { href: TAILSCALE_DOWNLOAD, words: "Get Tailscale" } };
    case "stopped":
      return { text: "Tailscale is on this computer, but it is stopped. Start Tailscale, then come back.", tone: "attention", chip: null, link: null };
    case "needsLogin": {
      const { url } = tailscale.state;
      return {
        text: "Tailscale is on this computer, but it is not signed in. Sign in to Tailscale, then come back.",
        tone: "attention",
        chip: null,
        link: url === null ? null : { href: url, words: "Sign in to Tailscale" },
      };
    }
    case "running":
      return { text: "Tailscale found on this computer", tone: "success", chip: "Found", link: null };
  }
}

/** The switch's action now: TURN ON WITH TAILSCALE, TURN OFF, or none (off with no running Tailscale to serve through). */
export type RemoteAction = "remote.on" | "remote.off" | null;

/** On is TURN OFF, whatever Tailscale says (a P5 store opens on with Tailscale missing); off is TURN ON only with Tailscale running. */
export function remoteAction({ enabled, tailscale }: GatewayView): RemoteAction {
  if (enabled) {
    return "remote.off";
  }
  return tailscale.state.kind === "running" ? "remote.on" : null;
}

/**
 * The section's action buttons: the switch's action, and TURN ON WITH TAILSCALE beside TURN OFF while on with Tailscale
 * running and no serve handler of Jarvis's (final review I4: a v0.3.0 store with Jarvis's old loopback handler reads
 * serve `off` on a Mac; the engine's `remote.on` replaces that handler while the gateway is on).
 */
export function remoteActions(view: GatewayView): Array<Exclude<RemoteAction, null>> {
  const action = remoteAction(view);
  if (action === null) {
    return [];
  }
  const serveAgain = action === "remote.off" && view.tailscale.state.kind === "running" && view.tailscale.serve.kind === "off";
  return serveAgain ? ["remote.on", "remote.off"] : [action];
}

/**
 * Where the Remote HUD stands, by the listener and Jarvis's serve handler: off; on and served (`on`, the address);
 * on while serve starts; on with a serve that failed (Tailscale's words, its link, its command); or on with no serve
 * (`listening`: the loopback listener alone, a P5 store's).
 */
export type RemoteStage =
  | { kind: "off" }
  | { kind: "starting" }
  | { kind: "on"; url: string }
  | { kind: "failed"; reason: string; link: string | null; command: string | null }
  | { kind: "listening" };

export function remoteStage({ enabled, tailscale: { serve } }: GatewayView): RemoteStage {
  if (!enabled) {
    return { kind: "off" };
  }
  switch (serve.kind) {
    case "off":
      return { kind: "listening" };
    case "starting":
      return { kind: "starting" };
    case "on":
      return { kind: "on", url: serve.url };
    case "failed":
      return { kind: "failed", reason: serve.reason, link: serve.link, command: serve.command };
  }
}

/** What the gateway's line says, and its tone: off is inactive, starting in progress, listening a success. */
export type GatewayState = { text: string; tone: Extract<Tone, "success" | "progress" | "inactive" | "danger"> };

/** The listener's line: off, listening on its loopback port, starting, or why its last bind failed. */
export function gatewayState({ enabled, port, listening, error }: GatewayView): GatewayState {
  if (!enabled) {
    return { text: "no listener", tone: "inactive" };
  }
  if (error !== null) {
    return { text: error, tone: "danger" };
  }
  return listening ? { text: `listening on 127.0.0.1:${port}`, tone: "success" } : { text: "starting…", tone: "progress" };
}

/** A pairing code as the desktop shows it, in two groups of four, for a device with no camera (D5). */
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
    const { code, expiresAt, url } = result as Record<string, unknown>;
    if (typeof code === "string" && typeof expiresAt === "string" && (typeof url === "string" || url === null || url === undefined)) {
      return { code, expiresAt, url: url ?? null };
    }
  }
  throw new Error("the engine's pairing code is malformed");
}

/**
 * A code the desktop holds: its expiry, the devices paired before it, and the engine generation that issued it (the
 * engine keeps its one pending code in memory only).
 */
export type IssuedCode = { expiresAt: string; before: ReadonlySet<string>; generation: number };

/** Why a code no longer pairs: the Remote HUD is not served, the engine that held it restarted, a device paired with a code since, or it expired. */
export type PairingEnd = "off" | "restarted" | "paired" | "expired";

/**
 * Why `code` ended at `now` (ms) under engine `generation`, or null while it is live. A Remote HUD that is not served
 * (or no snapshot yet) drops it: no address takes it. A new engine never held it. A device that paired with a code
 * since it was issued spent it (single use; one code at a time), read before its expiry. An expiry that does not read
 * is an expired code. Once ended it stays gone: the HUD drops the code.
 */
export function pairingEnd(code: IssuedCode, gateway: GatewayView | null, now: number, generation: number): PairingEnd | null {
  if (gateway === null || remoteStage(gateway).kind !== "on") {
    return "off";
  }
  if (code.generation !== generation) {
    return "restarted";
  }
  if (gateway.devices.some((device) => device.pairedBy === "code" && !code.before.has(device.id))) {
    return "paired";
  }
  return Date.parse(code.expiresAt) > now ? null : "expired";
}

/** What to do about the gateway's error, by its known starts; an error not known here is shown as the engine wrote it. */
const ERROR_HELP: readonly { starts: string; help: string }[] = [
  { starts: "no web root", help: "Rebuild the app so the HUD's files are beside it." },
  { starts: "the web root ", help: "Rebuild the app so the HUD's files are beside it." },
  { starts: "cannot listen on ", help: "Another program may hold the port: stop it, then turn the Remote HUD off and on." },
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
