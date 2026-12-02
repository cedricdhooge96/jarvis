import { useEffect, useId, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import type { PairingState } from "../hooks/usePairing";
import { useSendLock } from "../hooks/useSendLock";
import {
  connectedNow,
  deviceMayLine,
  DEVICES_CHANGE_WORDS,
  gatewayErrorLine,
  gatewayState,
  groupedCode,
  PAIR_BY_ITSELF_NOTE,
  pairByItselfWords,
  pairCountdown,
  pairedByWords,
  PAIRS_AGAIN_LINE,
  QR_LINE,
  remoteAction,
  remoteActions,
  remoteStage,
  tailscaleLine,
  TURN_ON_LINE,
  WINDOWS_PAIR_LINE,
  type RemoteAction,
  type RemoteStage,
} from "../model/gateway";
import { isReadOnly, readOnlyNote, type Role } from "../model/role";
import { sectionHelp, sectionLead } from "../model/settings/sections";
import type { ShownSetting } from "../model/settings/rows";
import { REMOTE_DEVICES_CHANGE_KEY, REMOTE_PAIR_BY_ITSELF_KEY, type SettingKey, type SettingValue } from "../model/settings/settings";
import { historyTime } from "../model/time";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Clock } from "../store/clock";
import { errorText, replyError, type Send } from "./send";
import { SettingsPairCards } from "./PairCard";
import { ShownSettingRow } from "./settings/ShownSettingRow";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { CardHead } from "./ui/CardHead";
import { Columns } from "./ui/Columns";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { Dialog } from "./ui/Dialog";
import { Ink } from "./ui/Ink";
import { MonoChip } from "./ui/MonoChip";
import { OneTimeCode } from "./ui/OneTimeCode";
import { Pane } from "./ui/Pane";
import { QrCode } from "./ui/QrCode";
import { ReasonList } from "./ui/ReasonList";
import { Cluster, Stack } from "./ui/Stack";
import { Switch } from "./ui/Switch";
import { TextLink } from "./ui/TextLink";

export type GatewaySectionProps = {
  /** The snapshot's gateway: the listener, the desktop's Tailscale, Jarvis's serve handler and the paired devices. */
  gateway: GatewayView;
  /** "Pair by itself" as its row shows it; none on a remote client, which only reads it. */
  settings: readonly ShownSetting[];
  /** Stages "pair by itself"; the Apply bar sends one `gateway.set`. */
  onStage(key: SettingKey, value: SettingValue): void;
  send: Send;
  /** The HUD's clock: the QR code's countdown reads it, and the devices' times are told by it. */
  clock: Clock;
  /** The HUD's role: a remote client sees the section but changes it only on the desktop (§10 rule 7, D4). */
  role: Role;
  /** The QR code's code: its ask, the code and its reasons, held by the HUD (`usePairing`). */
  pairing: PairingState;
  /**
   * The HUD's notice: each refusal shows there too, so one that lands after the section left the
   * page (another section shows, or Settings closed) is still seen; a write that goes through clears it.
   */
  onNotice(text: string | null): void;
};

/** Under the switch for paired devices (issue #10): what stays here whatever it says. */
const DEVICES_CHANGE_HINT = "Off by default. Set only here. Revoke undoes a device's changes. Pairing, machines, usage limits and this switch stay on this desktop.";

/** What a copy that the browser refused says in the notice. */
const COPY_REFUSED = "Not copied: the browser refused the clipboard. Type it from the screen.";

/** Each action's words: its button, and the notice of a refusal. */
const ACTION_WORDS = { "remote.on": { button: "Turn on with Tailscale", refused: "Turn on not sent" }, "remote.off": { button: "Turn off", refused: "Turn off not sent" } } as const;

/**
 * Settings' Remote HUD section (user-flow P6, board 7.4; spec §5.7). The switch line "Open Jarvis on your phone"
 * shows whether the Remote HUD is on and acts at once: TURN ON WITH TAILSCALE sends `remote.on`, TURN OFF `remote.off`
 * (D7: they change Tailscale's config, which no Apply stages); the HUD holds no "switched on" state of its own. Then
 * Tailscale's pane: its state (D12 with GET TAILSCALE, D14's lines with Tailscale's link), the turn-on or turn-off,
 * and once served the address with Copy and the one-time QR code of the engine's pair address with its countdown and
 * the code in two groups (D5), asked by itself once per time it is served, and under it the PAIR cards of the open asks (Ruling P6-R6:
 * Settings is modal, so the HUD's cards behind it cannot be pressed); then "pair by itself" (a staged setting,
 * D7; on the loopback channel D2's line in its place). Then the paired devices, each "paired by itself" or "confirmed
 * by you" (Ruling P6-R4) with REVOKE (asked first; D18's line for one that pairs again by itself), and what a paired
 * device may do.
 *
 * A remote client only reads it (`isReadOnly`): on or off, Tailscale's line, the address and the devices, with the
 * lock's line, no control, no QR code and no ask for a code (D4); it shows the PAIR cards, which a paired device may press.
 */
export function GatewaySection({ gateway, settings, onStage, send, clock, role, pairing, onNotice }: GatewaySectionProps) {
  const reqPrefix = useId();
  const sends = useRef(0);
  const [reasons, setReasons] = useState<string[]>([]);
  const [actionReasons, setActionReasons] = useState<string[]>([]);
  const [acting, setActing] = useState<RemoteAction>(null);
  // RE-CHECK's `remote.check` on its way (board 7.4, Ruling P6-R5).
  const [checking, setChecking] = useState(false);
  const checkedOnOpen = useRef(false);
  // The device Revoke asks about; it keeps its name while the question closes.
  const [revoking, setRevoking] = useState<{ device: DeviceView | null; isAsking: boolean }>({ device: null, isAsking: false });
  const revokeFocus = useRef<HTMLElement | null>(null);
  // The devices whose revoke is on its way: the row's Revoke says so until the row goes.
  const revokes = useSendLock();
  // Each row's Revoke and the switch: where the focus goes once a revoked row leaves.
  const revokeButtons = useRef(new Map<string, HTMLButtonElement>());
  const switchRef = useRef<HTMLButtonElement>(null);
  const readOnly = isReadOnly(role, "gateway");
  const pairByItself = readOnly ? undefined : settings.find(({ setting }) => setting.key === REMOTE_PAIR_BY_ITSELF_KEY);
  const devicesChange = readOnly ? undefined : settings.find(({ setting }) => setting.key === REMOTE_DEVICES_CHANGE_KEY);
  const stage = remoteStage(gateway);
  const action = remoteAction(gateway);
  const served = stage.kind === "on";
  const { pairing: code, asked, sending: asking, pair } = pairing;

  // Served on the desktop: the QR code's code is asked for by itself, once (`asked`), so a refusal or an expiry never loops.
  useEffect(() => {
    if (!readOnly && served && code === null && !asked && !asking) {
      void pair();
    }
  }, [readOnly, served, code, asked, asking, pair]);

  async function act(type: Exclude<RemoteAction, null>) {
    if (acting !== null) {
      return;
    }
    sends.current += 1;
    setActing(type);
    let refused: string[];
    try {
      const reply = await send({ type, req: `${reqPrefix}-${sends.current}` });
      refused = reply.ok ? [] : replyError(reply).split("\n");
    } catch (error) {
      refused = [errorText(error)];
    }
    setActing(null);
    setActionReasons(refused);
    onNotice(refused.length === 0 ? null : `${ACTION_WORDS[type].refused}: ${refused.join("; ")}`);
  }

  /** `remote.check`: the engine reads Tailscale now, on or off, and the snapshot shows it (Task 9). */
  async function check() {
    if (checking) {
      return;
    }
    sends.current += 1;
    setChecking(true);
    let refused: string[];
    try {
      const reply = await send({ type: "remote.check", req: `${reqPrefix}-${sends.current}` });
      refused = reply.ok ? [] : replyError(reply).split("\n");
    } catch (error) {
      refused = [errorText(error)];
    }
    setChecking(false);
    setActionReasons(refused);
    onNotice(refused.length === 0 ? null : `Re-check not sent: ${refused.join("; ")}`);
  }

  // The section opened on the desktop: Tailscale is read once, so an off section shows what is there now (the engine
  // reads it by itself only while the Remote HUD is on, D9).
  useEffect(() => {
    if (!readOnly && !checkedOnOpen.current) {
      checkedOnOpen.current = true;
      void check();
    }
  });

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      onNotice(COPY_REFUSED);
    }
  }

  async function revokeDevice(device: DeviceView): Promise<boolean> {
    sends.current += 1;
    try {
      const reply = await send({ type: "gateway.revoke", req: `${reqPrefix}-${sends.current}`, device: device.id });
      const refused = reply.ok ? [] : replyError(reply).split("\n");
      setReasons(refused);
      onNotice(reply.ok ? null : `Revoke not sent: ${refused.join("; ")}`);
      return reply.ok;
    } catch (error) {
      setReasons([errorText(error)]);
      onNotice(`Revoke not sent: ${errorText(error)}`);
      return false;
    }
  }

  function revoke() {
    const { device } = revoking;
    // The question returns the focus to the device's Revoke; once the revoke went through, its row is
    // gone, and the focus moves on to the next row's Revoke, else the switch. A refused one keeps it.
    setRevoking({ device, isAsking: false });
    if (device && revokes.start(device.id)) {
      const others = gateway.devices.filter(({ id }) => id !== device.id);
      const next = others[gateway.devices.findIndex(({ id }) => id === device.id)] ?? others.at(-1);
      void revokeDevice(device).then((went) => {
        revokes.finish(device.id);
        if (went) {
          ((next && revokeButtons.current.get(next.id)) ?? switchRef.current)?.focus();
        }
      });
    }
  }

  const line = tailscaleLine(gateway);
  // The listener's error is the section's banner; its other states are a line in Tailscale's pane.
  const error =
    gateway.enabled && gateway.error !== null ? (
      <Banner tone="danger" role="alert" data-part="gateway-state">
        {gatewayErrorLine(gateway.error)}
      </Banner>
    ) : null;
  const tailscale = (
    <Stack gap="normal">
      <Cluster>
        <Pane.Note tone={line.tone} data-part="tailscale-line">
          {line.text}
        </Pane.Note>
        {line.chip === null ? null : (
          <MonoChip.State tone="success" data-part="tailscale-found">
            {line.chip}
          </MonoChip.State>
        )}
        {readOnly ? null : (
          <Button variant="secondary" data-action="remote-check" aria-disabled={checking || undefined} onClick={() => void check()}>
            Re-check
          </Button>
        )}
      </Cluster>
      {line.link === null || readOnly ? null : (
        <Cluster>
          <TextLink look="button" href={line.link.href}>
            {line.link.words}
          </TextLink>
        </Cluster>
      )}
    </Stack>
  );

  const paneBody = (
    <Stack gap="loose">
      {tailscale}
      {readOnly ? null : <RemoteActions actions={remoteActions(gateway)} acting={acting} onAct={(type) => void act(type)} />}
      <ReasonList reasons={actionReasons} data-part="remote-reasons" />
      <ServeStage stage={stage} gateway={gateway} readOnly={readOnly} onCopy={(text) => void copy(text)} />
      {served && !readOnly ? <QrPairing pairing={pairing} clock={clock} /> : null}
      {/*
        Ruling P6-R6: the PAIR cards under the QR code too, as Settings is a modal dialog and the HUD's cards behind it
        cannot be pressed while the phone scans. Settings has no write lock of its own: a send while the engine
        restarts is refused on the card, which says so.
      */}
      <SettingsPairCards gateway={gateway} clock={clock} send={send} writable />

      {/* "Pair by itself" always shows, so a Changed or Search link lands on its row; on the loopback channel D2's line says why it pairs nothing by itself. */}
      {pairByItself === undefined ? (
        <Pane.Note tone="plain" data-part="pair-by-itself">{`${pairByItselfWords(gateway.tailscale.login)}: ${gateway.pairByItself ? "on" : "off"}`}</Pane.Note>
      ) : (
        <ShownSettingRow shown={pairByItself} hint={pairByItselfWords(gateway.tailscale.login)}>
          <Switch
            checked={pairByItself.value === true}
            tone={pairByItself.tone === "staged" ? "staged" : "live"}
            label={pairByItself.value === true ? "On" : "Off"}
            aria-label="Pair by itself"
            data-action="pair-by-itself"
            onCheckedChange={(on) => onStage(REMOTE_PAIR_BY_ITSELF_KEY, on)}
          />
        </ShownSettingRow>
      )}
      {gateway.channel === "loopback" ? (
        <Pane.Note tone="muted" data-part="pair-by-itself-windows">
          {WINDOWS_PAIR_LINE}
        </Pane.Note>
      ) : (
        <Pane.Note tone="muted" data-part="pair-by-itself-note">
          {PAIR_BY_ITSELF_NOTE}
        </Pane.Note>
      )}
    </Stack>
  );

  return (
    <Dialog.Section look="page" title="Remote HUD" lead={sectionLead("remote")} help={sectionHelp("remote")} data-part="gateway" readOnly={readOnlyNote(role, "gateway")}>
      {error}
      {readOnly ? (
        <Pane.Note tone="plain" data-part="remote-state">
          {gateway.enabled ? "on" : "off"}
        </Pane.Note>
      ) : (
        <Switch
          ref={switchRef}
          checked={gateway.enabled}
          label="Open Jarvis on your phone"
          aria-label="Open Jarvis on your phone"
          data-action="remote-switch"
          // Off with no Tailscale running there is nothing to turn on: the pane below says what to do.
          disabled={action === null}
          aria-busy={acting !== null || undefined}
          onCheckedChange={() => {
            if (action !== null) {
              void act(action);
            }
          }}
        />
      )}
      {/* Tailscale's pane and the paired devices side by side as the width grows (issue #60). */}
      <Columns>
        <Stack gap="normal">
          {/* Served, the pane wears the accent's edge: Jarvis serves it (board 7.4, board 0.1's cyan). */}
          {served ? <Pane.Selected data-part="tailscale">{paneBody}</Pane.Selected> : <Pane as="div" data-part="tailscale">{paneBody}</Pane>}
          <ReasonList reasons={reasons} data-part="gateway-reasons" />
        </Stack>
        <Stack gap="normal" data-part="paired-devices">
          <Pane.Label>Paired devices</Pane.Label>
          <DeviceList
            gateway={gateway}
            clock={clock}
            readOnly={readOnly}
            revokes={revokes}
            revokeButtons={revokeButtons}
            onRevoke={(device, button) => {
              revokeFocus.current = button;
              setRevoking({ device, isAsking: true });
            }}
          />
          {/* Issue #10: the desktop's switch for what paired devices may change; a remote tab reads it only (the engine refuses it from there). */}
          {devicesChange === undefined ? (
            <Pane.Note tone="plain" data-part="devices-change">{`${DEVICES_CHANGE_WORDS}: ${gateway.devicesChangeWhatRuns ? "on" : "off"}`}</Pane.Note>
          ) : (
            <ShownSettingRow shown={devicesChange} hint={DEVICES_CHANGE_HINT}>
              <Switch
                checked={devicesChange.value === true}
                tone={devicesChange.tone === "staged" ? "staged" : "live"}
                label={devicesChange.value === true ? "On" : "Off"}
                aria-label={DEVICES_CHANGE_WORDS}
                data-action="devices-change"
                onCheckedChange={(on) => onStage(REMOTE_DEVICES_CHANGE_KEY, on)}
              />
            </ShownSettingRow>
          )}
          <Pane.Note tone="muted" data-part="device-may">
            {deviceMayLine(gateway)}
          </Pane.Note>
        </Stack>
      </Columns>
      <ConfirmDialog
        open={revoking.isAsking}
        title={`Revoke ${revoking.device?.name ?? ""}?`}
        // D18: Tailscale's headers name no device, so one that paired by itself pairs again while the switch is on.
        {...(revoking.device?.pairedBy === "itself" && gateway.pairByItself ? { detail: PAIRS_AGAIN_LINE } : {})}
        confirmLabel="Revoke"
        tone="danger"
        onConfirm={revoke}
        onCancel={() => setRevoking({ device: revoking.device, isAsking: false })}
        returnFocus={revokeFocus}
        data-part="revoke-device-dialog"
      />
    </Dialog.Section>
  );
}

/**
 * TURN ON WITH TAILSCALE with its line while off (only with Tailscale running), TURN OFF while on, and both while on with
 * Tailscale running and no serve handler of Jarvis's (final review I4); each acts at once.
 */
function RemoteActions({ actions, acting, onAct }: { actions: Array<Exclude<RemoteAction, null>>; acting: RemoteAction; onAct(type: Exclude<RemoteAction, null>): void }) {
  if (actions.length === 0) {
    return null;
  }
  const buttons = actions.map((action) => (
    <Button key={action} variant={action === "remote.on" ? "primary" : "secondary"} data-action={action === "remote.on" ? "remote-on" : "remote-off"} aria-disabled={acting !== null || undefined} onClick={() => onAct(action)}>
      {ACTION_WORDS[action].button}
    </Button>
  ));
  return actions.includes("remote.on") ? (
    <Stack gap="tight">
      <Cluster>{buttons}</Cluster>
      <Pane.Note tone="muted" data-part="turn-on-line">
        {TURN_ON_LINE}
      </Pane.Note>
    </Stack>
  ) : (
    <Cluster>{buttons}</Cluster>
  );
}

type ServeStageProps = { stage: RemoteStage; gateway: GatewayView; readOnly: boolean; onCopy(text: string): void };

/**
 * Where the Remote HUD stands while on: the address Tailscale serves with Copy (cyan: Jarvis serves it), serve starting,
 * a serve that failed in red with Tailscale's words, its link and its command with Copy (D14), or the loopback
 * listener's line alone (a P5 store's, with no serve). Nothing while off.
 */
function ServeStage({ stage, gateway, readOnly, onCopy }: ServeStageProps) {
  switch (stage.kind) {
    case "off":
      return null;
    case "listening":
      return gateway.error === null ? (
        <Pane.Note tone="muted" role="status" data-part="gateway-state">
          {gatewayState(gateway).text}
        </Pane.Note>
      ) : null;
    case "starting":
      return (
        <Pane.Note tone="muted" role="status" data-part="serve-starting">
          Tailscale starts to serve the HUD…
        </Pane.Note>
      );
    case "failed":
      return (
        <Banner tone="danger" role="alert" as="div" data-part="serve-failed">
          <span>{`Tailscale did not serve the HUD: ${stage.reason}`}</span>
          {stage.link === null || readOnly ? null : (
            <Cluster>
              <TextLink look="button" href={stage.link}>
                {"Open Tailscale's page"}
              </TextLink>
            </Cluster>
          )}
          {stage.command === null ? null : (
            <Cluster>
              <MonoChip data-part="serve-command">{stage.command}</MonoChip>
              {readOnly ? null : (
                <Button aria-label="Copy the command" data-action="copy-serve-command" onClick={() => onCopy(stage.command ?? "")}>
                  Copy
                </Button>
              )}
            </Cluster>
          )}
        </Banner>
      );
    case "on":
      return (
        <Stack gap="tight">
          <Pane.Label>Address</Pane.Label>
          <Cluster>
            <Ink tone="progress" face="mono" data-part="address">
              {stage.url}
            </Ink>
            {readOnly ? null : (
              <Button aria-label="Copy the address" data-action="copy-address" onClick={() => onCopy(stage.url)}>
                Copy
              </Button>
            )}
          </Cluster>
        </Stack>
      );
  }
}

/**
 * The one-time QR code (D5, board 7.4): the engine's pair address as a picture (none while the engine gives no address),
 * what it is for, the code in two groups for a device with no camera, and its countdown; once no code holds after an ask
 * (it expired, was spent, the engine restarted, or the ask was refused), New QR code. A new code replaces the one before.
 */
function QrPairing({ pairing, clock }: { pairing: PairingState; clock: Clock }) {
  const { pairing: code, sending, expired, asked, reasons, pair } = pairing;
  if (code !== null) {
    return (
      <Cluster>
        {code.url === null ? null : <QrCode value={code.url} label="QR code to pair a phone" />}
        <Stack gap="tight">
          <Pane.Note tone="muted" data-part="qr-line">
            {QR_LINE}
          </Pane.Note>
          <OneTimeCode size="row" data-part="pair-code">
            {groupedCode(code.code)}
          </OneTimeCode>
          <PairCountdown expiresAt={code.expiresAt} clock={clock} />
        </Stack>
      </Cluster>
    );
  }
  return (
    <Stack gap="tight">
      {sending ? (
        <Pane.Note tone="muted" role="status" data-part="qr-making">
          Making a QR code…
        </Pane.Note>
      ) : null}
      {expired ? (
        <Pane.Note tone="muted" role="status" data-part="qr-expired">
          The QR code expired.
        </Pane.Note>
      ) : null}
      <ReasonList reasons={reasons} data-part="pair-reasons" />
      {/* Once a code was asked and none holds (it expired, a device paired with it, the engine restarted, or the ask was refused), the user asks for the next one. */}
      {sending || !asked ? null : (
        <Cluster>
          <Button data-action="new-qr-code" onClick={() => void pair()}>
            New QR code
          </Button>
        </Cluster>
      )}
    </Stack>
  );
}

/** A code's time left: the one part that reads the 1 Hz clock, so a tick re-renders it alone. */
function PairCountdown({ expiresAt, clock }: { expiresAt: string; clock: Clock }) {
  const now = useSyncExternalStore(clock.subscribe, clock.now);
  return (
    <Pane.Note tone="attention" data-part="pair-countdown">
      {pairCountdown(expiresAt, now)}
    </Pane.Note>
  );
}

type DeviceListProps = {
  /** The gateway: its devices, and a device reads connected now only while it listens. */
  gateway: GatewayView;
  clock: Clock;
  readOnly: boolean;
  /** The revokes on their way: the row's Revoke says so. */
  revokes: ReturnType<typeof useSendLock>;
  /** Each row's Revoke, by device id: the focus's next place once a revoked row leaves. */
  revokeButtons: RefObject<Map<string, HTMLButtonElement>>;
  onRevoke(device: DeviceView, button: HTMLButtonElement): void;
};

/** The paired devices, a row each: its name, how it paired, "connected now" while it holds a socket, when it was paired and last seen, and Revoke. */
function DeviceList({ gateway, clock, readOnly, revokes, revokeButtons, onRevoke }: DeviceListProps) {
  if (gateway.devices.length === 0) {
    return (
      <Pane.Note tone="muted" data-part="no-devices">
        No paired device
      </Pane.Note>
    );
  }
  return (
    <Pane.List>
      {gateway.devices.map((device) => {
        const by = pairedByWords(device);
        return (
          <Pane.Row key={device.id} data-device={device.name}>
            {/* The name from the engine's fixed lists (D6); Revoke at the line's end, under it on a short line. */}
            <CardHead>
              <CardHead.Name>
                {device.name}
                {connectedNow(device, gateway) ? (
                  <Ink tone="success" data-part="connected-now">
                    {" · connected now"}
                  </Ink>
                ) : null}
              </CardHead.Name>
              <CardHead.Actions>
                <MonoChip.State tone={by.tone} data-part="paired-by">
                  {by.words}
                </MonoChip.State>
                {readOnly ? null : (
                  <Button
                    variant="danger"
                    aria-label={`Revoke ${device.name}`}
                    data-action="revoke-device"
                    aria-disabled={revokes.has(device.id) || undefined}
                    ref={(button) => {
                      if (button) {
                        revokeButtons.current.set(device.id, button);
                      }
                      return () => {
                        revokeButtons.current.delete(device.id);
                      };
                    }}
                    onClick={(event) => {
                      if (!revokes.has(device.id)) {
                        onRevoke(device, event.currentTarget);
                      }
                    }}
                  >
                    {revokes.has(device.id) ? "Revoking…" : "Revoke"}
                  </Button>
                )}
              </CardHead.Actions>
            </CardHead>
            <Pane.Note tone="muted" data-part="device-times">
              {`paired ${historyTime(device.pairedAt, clock.now())} · last seen ${historyTime(device.lastSeenAt, clock.now())}`}
            </Pane.Note>
          </Pane.Row>
        );
      })}
    </Pane.List>
  );
}
