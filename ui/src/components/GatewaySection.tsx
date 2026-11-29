import { useEffect, useId, useRef, useState, useSyncExternalStore, type KeyboardEvent, type RefObject } from "react";
import type { PairingState } from "../hooks/usePairing";
import { useSendLock } from "../hooks/useSendLock";
import {
  DEFAULT_OFF,
  deviceNameError,
  connectedNow,
  gatewayErrorLine,
  gatewayState,
  groupedCode,
  mayPair,
  NOT_LISTENING,
  PAIR_OPENS_LINE,
  pairExpiredLine,
  pairReplacingLine,
  pairCountdown,
  portNote,
  portOf,
  setUpCommand,
  UNTIL_APPLY,
  untilApply,
} from "../model/gateway";
import { isReadOnly, readOnlyNote, type Role } from "../model/role";
import { sectionLead, STEP_HEADS, stepShows } from "../model/settings/sections";
import type { ShownSetting } from "../model/settings/rows";
import { REMOTE_ENABLED_KEY, REMOTE_PORT_KEY, type SettingKey, type SettingValue } from "../model/settings/settings";
import { historyTime } from "../model/time";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Clock } from "../store/clock";
import { errorText, replyError, type Send } from "./send";
import { ShownSettingRow } from "./settings/ShownSettingRow";
import { ActionsRow } from "./ui/ActionsRow";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { Dialog } from "./ui/Dialog";
import { FactList } from "./ui/FactList";
import { Ink } from "./ui/Ink";
import { MonoChip } from "./ui/MonoChip";
import { OneTimeCode } from "./ui/OneTimeCode";
import { CardHead } from "./ui/CardHead";
import { Pane } from "./ui/Pane";
import { ReasonList } from "./ui/ReasonList";
import { Switch } from "./ui/Switch";
import { TextField } from "./ui/TextField";

export type GatewaySectionProps = {
  /** The snapshot's gateway: its settings, the listener's last report and the paired devices. */
  gateway: GatewayView;
  /** The toggle and the port as their rows show them; none on a remote client, which only reads them. */
  settings: readonly ShownSetting[];
  /** Stages the toggle or the port; the Apply bar sends one `gateway.set`. */
  onStage(key: SettingKey, value: SettingValue): void;
  send: Send;
  /** The HUD's clock: a pairing code's countdown reads it, and the devices' times are told by it. */
  clock: Clock;
  /** The HUD's role: a remote client sees the gateway but changes it only on the desktop (spec §5.2). */
  role: Role;
  /** Pair a device, the section's second step: its open, request, code and reasons, held by the HUD (`usePairing`). */
  pairing: PairingState;
  /**
   * The HUD's notice: each refusal shows there too, so one that lands after the section left the
   * page (another section shows, or Settings closed) is still seen; a write that goes through clears it.
   */
  onNotice(text: string | null): void;
};

/** What a copy that the browser refused says in the notice. */
const COPY_REFUSED = "The code was not copied: the browser refused the clipboard. Type it from the screen.";

/**
 * Settings' Remote HUD section (Remote Part B, spec §5.2, §5.3; Settings spec §6): the toggle of the
 * engine's loopback listener and its port as staged rows (the Apply bar sends them), each with its
 * line (the listener's state, what Apply does); the gateway's error, when it has one, as the
 * section's banner; while off, the set-up's three steps with the port's command. Then the paired
 * devices under Pair a device: each with "connected now" while it holds a socket, when it was
 * paired and last seen, and Revoke (asked first). Pair and Revoke act at once, a refusal listing the
 * engine's reasons.
 *
 * Pair a device is the section's second step (`pairing`): the name, then the code in two groups of
 * four with its countdown, Copy, New code and Cancel, the devices below. At the wide breakpoint it
 * takes the section's place above the devices; below it, a screen of its own with Back. It closes by
 * itself once the device paired.
 *
 * A remote client only reads it (`isReadOnly`): whether it is on and its port as text, its state and
 * the devices, with the lock's line and no toggle, field, Pair or Revoke. Its own device is not
 * marked: the gateway's `paired` answer gives the tab a token and no name.
 */
export function GatewaySection({ gateway, settings, onStage, send, clock, role, pairing, onNotice }: GatewaySectionProps) {
  const reqPrefix = useId();
  const pairOpensId = useId();
  const sends = useRef(0);
  const [reasons, setReasons] = useState<string[]>([]);
  // The device Revoke asks about; it keeps its name while the question closes.
  const [revoking, setRevoking] = useState<{ device: DeviceView | null; isAsking: boolean }>({ device: null, isAsking: false });
  const revokeFocus = useRef<HTMLElement | null>(null);
  // The devices whose revoke is on its way: the row's Revoke says so until the row goes.
  const revokes = useSendLock();
  // Each row's Revoke and Pair a device: where the focus goes once a revoked row leaves.
  const revokeButtons = useRef(new Map<string, HTMLButtonElement>());
  const openPairRef = useRef<HTMLButtonElement>(null);
  const stepRef = useRef<HTMLElement>(null);
  const enabled = settings.find(({ setting }) => setting.key === REMOTE_ENABLED_KEY);
  const port = settings.find(({ setting }) => setting.key === REMOTE_PORT_KEY);
  const readOnly = isReadOnly(role, "gateway");
  // A remote client has no Remote HUD setting to stage: it reads them.
  const rows = readOnly || enabled === undefined || port === undefined ? null : { enabled, port };
  const state = gatewayState(gateway);
  const stepShown = stepShows("remote", pairing.open, role);
  // Whether the step showed at the last render: the focus follows it in and out.
  const stepWas = useRef(stepShown);

  // The step's focus moves, whatever shut it (Cancel, Back, a pairing that took, Escape in Settings):
  // in, its first field or button; out, Pair a device. A section shown with the step open moves nothing.
  useEffect(() => {
    if (stepWas.current === stepShown) {
      return;
    }
    stepWas.current = stepShown;
    if (stepShown) {
      stepRef.current?.querySelector<HTMLElement>("input, button")?.focus();
    } else {
      openPairRef.current?.focus();
    }
  }, [stepShown]);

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
    // gone, and the focus moves on to the next row's Revoke, else Pair a device. A refused one keeps it.
    setRevoking({ device, isAsking: false });
    if (device && revokes.start(device.id)) {
      const others = gateway.devices.filter(({ id }) => id !== device.id);
      const next = others[gateway.devices.findIndex(({ id }) => id === device.id)] ?? others.at(-1);
      void revokeDevice(device).then((went) => {
        revokes.finish(device.id);
        if (went) {
          // With the step open there is no Pair a device: its first field or button takes it.
          const home = openPairRef.current ?? stepRef.current?.querySelector<HTMLElement>("input, button");
          ((next && revokeButtons.current.get(next.id)) ?? home)?.focus();
        }
      });
    }
  }

  const devices = (
    <DeviceList
      gateway={gateway}
      devices={gateway.devices}
      clock={clock}
      readOnly={readOnly}
      revokes={revokes}
      revokeButtons={revokeButtons}
      onRevoke={(device, button) => {
        revokeFocus.current = button;
        setRevoking({ device, isAsking: true });
      }}
    />
  );
  const step = stepShown ? <PairStep stepRef={stepRef} gateway={gateway} pairing={pairing} clock={clock} onNotice={onNotice} /> : null;
  // The gateway's error is the section's banner; the listener's other states are its toggle's line.
  const error =
    gateway.enabled && gateway.error !== null ? (
      <Banner tone="danger" role="alert" data-part="gateway-state">
        {gatewayErrorLine(gateway.error)}
      </Banner>
    ) : null;

  // Why a Revoke was refused: under the step too, whose devices keep their Revoke.
  const revokeReasons = <ReasonList reasons={reasons} data-part="gateway-reasons" />;

  return (
    <Dialog.Section
      look="page"
      // The step has its own head: where it is, and what to do (S-e).
      title={stepShown ? STEP_HEADS.pair.title : "Remote HUD"}
      lead={stepShown ? <span data-part="pair-lead">{STEP_HEADS.pair.lead}</span> : sectionLead("remote")}
      data-part="gateway"
      readOnly={readOnlyNote(role, "gateway")}
    >
      {step !== null ? (
        <>
          {/* The phone: the step is a screen of its own; Settings' head bar holds its Back, which keeps its code. */}
          {/* A listener that failed meanwhile says why Pair no longer sends. */}
          {error}
          {step}
          {revokeReasons}
          <Pane.Label>Paired devices</Pane.Label>
          {devices}
        </>
      ) : (
        <>
          {error}
          {rows === null ? (
            <>
              <FactList look="rows">
                <FactList.Item term="Remote HUD">{gateway.enabled ? "on" : "off"}</FactList.Item>
                <FactList.Item term="Port" kind="code">
                  {String(gateway.port)}
                </FactList.Item>
              </FactList>
              {error === null ? (
                <Pane.Note tone="muted" role="status" data-part="gateway-state">
                  {state.text}
                </Pane.Note>
              ) : null}
            </>
          ) : (
            <>
              <ShownSettingRow
                shown={rows.enabled}
                note={
                  // Staged, the mark says what Apply will do and the state what is true until then.
                  rows.enabled.tone === "staged" ? (
                    error === null ? (
                      <>
                        <span role="status" data-part="gateway-state">
                          {state.text}
                        </span>
                        {` ${UNTIL_APPLY}`}
                      </>
                    ) : (
                      untilApply(NOT_LISTENING)
                    )
                  ) : (
                    <>
                      {rows.enabled.tone === "set" ? `${DEFAULT_OFF} · ` : null}
                      {error === null ? (
                        <span role="status" data-part="gateway-state">
                          {state.text}
                        </span>
                      ) : (
                        NOT_LISTENING
                      )}
                    </>
                  )
                }
              >
                <Switch
                  checked={rows.enabled.value === true}
                  tone={rows.enabled.tone === "staged" ? "staged" : "live"}
                  label={rows.enabled.value === true ? "On" : "Off"}
                  aria-label="Remote HUD"
                  data-action="gateway-toggle"
                  onCheckedChange={(on) => onStage(REMOTE_ENABLED_KEY, on)}
                />
              </ShownSettingRow>
              <ShownSettingRow shown={rows.port} note={portNote(gateway)}>
                <TextField
                  label="Port"
                  labelLook="hidden"
                  inputMode="numeric"
                  autoComplete="off"
                  value={rows.port.value === null ? "" : String(rows.port.value)}
                  error={rows.port.refusal}
                  data-part="gateway-port"
                  onChange={(event) => onStage(REMOTE_PORT_KEY, event.currentTarget.value)}
                />
              </ShownSettingRow>
              {gateway.enabled ? null : <SetUp port={portOf(String(rows.port.value ?? "")) ?? gateway.port} />}
            </>
          )}
          {revokeReasons}
          {pairing.paired === null || readOnly ? null : <Pane.Note tone="success" role="status" data-part="paired">{`${pairing.paired} is paired.`}</Pane.Note>}
          {readOnly ? (
            <Pane.Label>Paired devices</Pane.Label>
          ) : (
            <>
              <ActionsRow subject="Paired devices" verbs={["pair", "revoke"]}>
                {/* Shut, it keeps the focus a last Revoke hands it: `aria-disabled`, its press guarded. */}
                <Button
                  ref={openPairRef}
                  variant="primary"
                  data-action="open-pair"
                  aria-disabled={!mayPair(gateway) || undefined}
                  aria-describedby={mayPair(gateway) ? undefined : pairOpensId}
                  onClick={() => {
                    if (mayPair(gateway)) {
                      pairing.show();
                    }
                  }}
                >
                  Pair a device
                </Button>
              </ActionsRow>
              {mayPair(gateway) ? null : (
                <Pane.Note tone="muted" id={pairOpensId} data-part="pair-opens">
                  {PAIR_OPENS_LINE}
                </Pane.Note>
              )}
            </>
          )}
          {devices}
        </>
      )}
      <ConfirmDialog
        open={revoking.isAsking}
        title={`Revoke ${revoking.device?.name ?? ""}?`}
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

/** The set-up while the gateway is off: three steps, the second the command that serves `port` on the tailnet. */
function SetUp({ port }: { port: number }) {
  return (
    <Pane as="div" data-part="set-up">
      <Pane.Label>Set up, 3 steps</Pane.Label>
      <Pane.Note tone="plain">1. Turn it on and Apply. The engine listens on 127.0.0.1 only.</Pane.Note>
      <Pane.Note tone="plain">
        {"2. On this PC: "}
        <MonoChip data-part="set-up-command">{setUpCommand(port)}</MonoChip>
      </Pane.Note>
      <Pane.Note tone="plain">3. Pair a device here, open the tailnet address on it, type the code.</Pane.Note>
    </Pane>
  );
}

type DeviceListProps = {
  /** The gateway: a device reads connected now only while it listens. */
  gateway: GatewayView;
  devices: readonly DeviceView[];
  clock: Clock;
  readOnly: boolean;
  /** The revokes on their way: the row's Revoke says so. */
  revokes: ReturnType<typeof useSendLock>;
  /** Each row's Revoke, by device id: the focus's next place once a revoked row leaves. */
  revokeButtons: RefObject<Map<string, HTMLButtonElement>>;
  onRevoke(device: DeviceView, button: HTMLButtonElement): void;
};

/** The paired devices, a row each: its name, "connected now" while it holds a socket, when it was paired and last seen, and Revoke. */
function DeviceList({ gateway, devices, clock, readOnly, revokes, revokeButtons, onRevoke }: DeviceListProps) {
  if (devices.length === 0) {
    return (
      <Pane.Note tone="muted" data-part="no-devices">
        No paired device
      </Pane.Note>
    );
  }
  return (
    <Pane.List>
      {devices.map((device) => (
        <Pane.Row key={device.id} data-device={device.name}>
          {/* The name as the user typed it; Revoke at the line's end, under it on a short line. */}
          <CardHead>
            <CardHead.Name>
              {device.name}
              {connectedNow(device, gateway) ? (
                <Ink tone="success" data-part="connected-now">
                  {" · connected now"}
                </Ink>
              ) : null}
            </CardHead.Name>
            {readOnly ? null : (
              <CardHead.Actions>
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
              </CardHead.Actions>
            )}
          </CardHead>
          <Pane.Note tone="muted" data-part="device-times">
            {`paired ${historyTime(device.pairedAt, clock.now())} · last seen ${historyTime(device.lastSeenAt, clock.now())}`}
          </Pane.Note>
        </Pane.Row>
      ))}
    </Pane.List>
  );
}

/** Enter in a field of Settings' form would submit it: the field sends on its own. */
function onEnter(send: (text: string) => void) {
  return (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      send(event.currentTarget.value);
    }
  };
}

type PairStepProps = {
  stepRef: RefObject<HTMLElement | null>;
  gateway: GatewayView;
  pairing: PairingState;
  clock: Clock;
  onNotice(text: string | null): void;
};

/**
 * Pair a device, the section's second step: the device's name (given here, at home, Ruling RB-3) and
 * Pair, then its one-time code, large and in two groups of four, with its countdown; Copy, New code
 * (the same name again: the engine replaces the code) and Cancel, and what happens next.
 */
function PairStep({ stepRef, gateway, pairing, clock, onNotice }: PairStepProps) {
  const { pairing: code, sending, reasons, expired } = pairing;
  const [name, setName] = useState("");
  const [nameError, setNameError] = useState<string | null>(null);

  function pair(typed: string) {
    const problem = deviceNameError(typed);
    setNameError(problem);
    // The listener may have gone since the step opened: Pair then sends nothing.
    if (problem === null && !sending && mayPair(gateway)) {
      void pairing.pair(typed);
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      onNotice(COPY_REFUSED);
    }
  }

  // Cancel drops the code here only: the engine keeps it until it expires or a new Pair replaces it.
  const cancel = (
    <Button data-action="cancel-pair" onClick={pairing.cancel}>
      Cancel
    </Button>
  );

  return (
    <Pane as="div" ref={stepRef as RefObject<HTMLDivElement | null>} data-part="pair">
      {code === null ? (
        <>
          <TextField
            label="Device name"
            placeholder="the phone or laptop to pair"
            autoComplete="off"
            value={name}
            error={nameError}
            data-part="device-name"
            onChange={(event) => setName(event.currentTarget.value)}
            onKeyDown={onEnter(pair)}
          />
          {expired === null ? null : (
            <Pane.Note tone="muted" role="status" data-part="pair-expired">
              {pairExpiredLine(expired)}
            </Pane.Note>
          )}
          <ReasonList reasons={reasons} data-part="pair-reasons" />
          <Pane.Actions>
            <Button variant="primary" data-action="pair-device" aria-disabled={sending || !mayPair(gateway)} onClick={() => pair(name)}>
              {sending ? "Pairing…" : "Pair"}
            </Button>
            {cancel}
          </Pane.Actions>
        </>
      ) : (
        <>
          <Pane.Label data-part="pair-for">{`Code for "${code.name}"`}</Pane.Label>
          {/* New code on its way: the engine replaces this code on receipt, so it shows no more, nor Copy. */}
          {sending ? (
            <Pane.Note tone="muted" role="status" data-part="pair-replacing">
              {pairReplacingLine(code.name)}
            </Pane.Note>
          ) : (
            <>
              <OneTimeCode data-part="pair-code">{groupedCode(code.code)}</OneTimeCode>
              <PairCountdown expiresAt={code.expiresAt} clock={clock} />
            </>
          )}
          <ReasonList reasons={reasons} data-part="pair-reasons" />
          <Pane.Actions>
            {sending ? null : (
              <Button data-action="copy-pair-code" onClick={() => void copy(code.code)}>
                Copy
              </Button>
            )}
            <Button data-action="new-pair-code" aria-disabled={sending} onClick={() => pair(code.name)}>
              {sending ? "Pairing…" : "New code"}
            </Button>
            {cancel}
          </Pane.Actions>
          <Pane.Label>What happens next</Pane.Label>
          <Pane.Note tone="muted" data-part="pair-next">
            {`Once ${code.name} takes the code, it opens the HUD on its own token, this step closes and the device shows below. A wrong code costs one of its tries.`}
          </Pane.Note>
        </>
      )}
    </Pane>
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
