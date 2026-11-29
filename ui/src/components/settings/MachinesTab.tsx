import { READ_ONLY_REPO_NOTE } from "../../model/role";
import type { ShownSetting } from "../../model/settings/rows";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { setupValueOf, stagedSetup } from "../../model/settings/setupRows";
import { ALL, added, machinesToAdd, moved, READ_ONLY_LINE, removed, tickedMachines, tieOf, tieRows, type Order, type TieMachineState } from "../../model/ties";
import type { HostView } from "../../protocol/generated/HostView";
import type { MachineTie } from "../../protocol/generated/MachineTie";
import type { RepoView } from "../../protocol/generated/RepoView";
import { RepoClones } from "../RepoClones";
import { Button } from "../ui/Button";
import { EntryList } from "../ui/EntryList";
import { MonoChip } from "../ui/MonoChip";
import { Pane } from "../ui/Pane";
import { PickList } from "../ui/PickList";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { Segmented } from "../ui/Segmented";
import { Cluster, Stack } from "../ui/Stack";
import { ShownSettingRow } from "./ShownSettingRow";

export type MachinesTabProps = {
  repo: string;
  /** The Setup row `machines` as its row shows it (`setupSettingsOf`); none before the repository's Setup shows. */
  shown: ShownSetting | undefined;
  /** The snapshot's machines: which names of an order are here, ticked, or gone. */
  hosts: readonly HostView[];
  /** The repository as the engine shows it: its clones and push right (D11, D13); null when it is not connected. */
  view: RepoView | null;
  /** Stages the Tie (its JSON), or none for Reset; Apply sends the repository's doc. */
  onStage(key: SettingKey, value: SettingValue): void;
  /** Try again of a failed clone (`repo.clone`, an action: at once); null on a remote tab. */
  onCloneAgain: ((host: string) => void) | null;
};

const MODES = [
  { value: "all", label: "All machines" },
  { value: "order", label: "These machines, in order" },
] as const;

/** What each mode means, under it. */
const MODE_LINES = {
  all: "All machines: every ticked machine, in the order of Settings › Machines.",
  order: "Jarvis takes the first free machine in this order. A machine without the clone gets it from Jarvis.",
} as const;

const STATE_CHIPS: Readonly<Record<Exclude<TieMachineState, "here">, { tone: "danger" | "attention"; words: string }>> = {
  gone: { tone: "danger", words: "gone" },
  unticked: { tone: "attention", words: "not ticked" },
};

/**
 * Settings › Repositories › Machines (user-flow P5, D10, P5-R5; the Tie): All machines, or these machines in an order,
 * each with Up, Down and Remove, and "+ Add machine" for a ticked machine the order does not name; a gone or unticked
 * name says so (what the order then holds back is the engine's hold, not worded here). An empty order is refused
 * before Apply (P5-C12). Every change waits for Apply, as any Setup row, with Reset back to All. Under it, the repository's clones on its machines with Try again (an action, at once),
 * and its push right. A remote tab reads it (the Tie is the desktop's).
 */
export function MachinesTab({ repo, shown, hosts, view, onStage, onCloneAgain }: MachinesTabProps) {
  return (
    <Stack data-part="machines-rows">
      {shown === undefined ? null : <TieRow shown={shown} hosts={hosts} onStage={onStage} />}
      {/* Parity M8: the lines under the Tie start at its row's left edge, with its spacing (board 3.11's frame). */}
      {view?.access !== "read" && (view === null || view.clones.length === 0) ? null : (
        <Stack gap="normal" inset="row" data-part="tie-facts">
          {view?.access === "read" ? <Pane.Note tone="attention">{READ_ONLY_LINE}</Pane.Note> : null}
          {view === null || view.clones.length === 0 ? null : (
            <div data-part="tie-clones" aria-label={`Clones of ${repo}`} role="group">
              <RepoClones clones={view.clones} onCloneAgain={onCloneAgain} />
            </div>
          )}
        </Stack>
      )}
    </Stack>
  );
}

function TieRow({ shown, hosts, onStage }: { shown: ShownSetting; hosts: readonly HostView[]; onStage: MachinesTabProps["onStage"] }) {
  const { setting } = shown;
  const readOnly = shown.setting.offer !== undefined && shown.setting.offer.values.length === 0;
  const tie = tieOf(setupValueOf(shown.value));
  const stage = (next: MachineTie) => onStage(setting.key, stagedSetup(next));
  return (
    <ShownSettingRow
      shown={shown}
      place="under"
      sourceAt="head"
      hint={<p data-part="tie-line">{MODE_LINES[tie.kind]}</p>}
      {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
      {...(shown.followsDefault || readOnly ? {} : { onUseDefault: () => onStage(setting.key, null) })}
    >
      <Stack>
        {readOnly ? (
          <ReadOnlyValue>{tie.kind === "all" ? MODES[0].label : MODES[1].label}</ReadOnlyValue>
        ) : (
          <Segmented
            label={setting.label}
            labelLook="hidden"
            tone={shown.tone === "staged" ? "staged" : "live"}
            value={tie.kind}
            options={MODES}
            data-setup-row="machines"
            // An order starts as All runs now: every ticked machine, in the machines' order.
            onValueChange={(kind) => stage(kind === "all" ? ALL : { kind: "order", machines: tickedMachines(hosts) })}
          />
        )}
        {tie.kind === "order" ? <OrderList tie={tie} hosts={hosts} readOnly={readOnly} onChange={stage} /> : null}
      </Stack>
    </ShownSettingRow>
  );
}

function OrderList({ tie, hosts, readOnly, onChange }: { tie: Order; hosts: readonly HostView[]; readOnly: boolean; onChange(next: Order): void }) {
  const rows = tieRows(tie, hosts);
  const toAdd = machinesToAdd(tie, hosts);
  return (
    <>
      <EntryList aria-label="The order">
        {rows.map(({ name, state }, index) => (
          <EntryList.Item key={name} text={`${index + 1}. ${name}`} data-tie-machine={name}>
            {state === "here" ? null : <MonoChip.State tone={STATE_CHIPS[state].tone}>{STATE_CHIPS[state].words}</MonoChip.State>}
            {readOnly ? null : (
              <Cluster>
                <Button variant="dim" aria-label={`Move ${name} up`} disabled={index === 0} onClick={() => onChange(moved(tie, name, -1))}>
                  Up
                </Button>
                <Button variant="dim" aria-label={`Move ${name} down`} disabled={index === rows.length - 1} onClick={() => onChange(moved(tie, name, 1))}>
                  Down
                </Button>
                <Button variant="dim" aria-label={`Remove ${name}`} onClick={() => onChange(removed(tie, name))}>
                  Remove
                </Button>
              </Cluster>
            )}
          </EntryList.Item>
        ))}
      </EntryList>
      {readOnly || toAdd.length === 0 ? null : (
        <PickList trigger="+ Add machine" action="add-tie-machine" part="tie-machines-to-add">
          {toAdd.map((name) => (
            <PickList.Item key={name} onPick={() => onChange(added(tie, name))} data-machine={name}>
              {name}
            </PickList.Item>
          ))}
        </PickList>
      )}
    </>
  );
}
