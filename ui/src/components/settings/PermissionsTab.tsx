import { useState } from "react";
import { addedEntry, allowEntries, entryRefusal, grants, removedEntry, shownList, tickedEntry } from "../../model/allowList";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { mineKeyOf } from "../../model/settings/myDefaults";
import { setupKeyOf, setupValueOf, stagedSetup } from "../../model/settings/setupRows";
import type { ShownSetting } from "../../model/settings/rows";
import type { AllowEntry } from "../../protocol/generated/AllowEntry";
import { AddField } from "../ui/AddField";
import { Button } from "../ui/Button";
import { EntryList } from "../ui/EntryList";
import { Label } from "../ui/Label";
import { MonoChip } from "../ui/MonoChip";
import { Segmented } from "../ui/Segmented";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { Stack } from "../ui/Stack";
import { ShownSettingRow } from "./ShownSettingRow";

export type PermissionsTabProps = {
  /** The repository, `owner/name`. */
  repo: string;
  /** Its two Setup rows of this page (`permissionMode`, `allowList`) as their rows show them (`setupSettingsOf`). */
  rows: readonly ShownSetting[];
  /** Ask mode's baseline as the engine derived it (`engineBaseline`): the list shows it first in Ask (D11). */
  baseline: readonly AllowEntry[];
  /** My defaults' allow list: an entry it holds reads MY DEFAULT, computed, never stored (D16); none in My defaults itself. */
  mine?: readonly AllowEntry[];
  /** Stages a row's value (its editor's, as JSON), or none for Reset; the Apply bar sends the repository's doc. */
  onStage(key: SettingKey, value: SettingValue): void;
};

const MODES = [
  { value: "safeAuto", label: "Safe auto" },
  { value: "ask", label: "Ask for every command" },
] as const;

/** What the mode does, under it (board 3.11; Decisions D9 and D11). */
const MODE_LINES = {
  safeAuto: "Safe auto: the agent tool's own safety check lets safe commands run. A held command comes to you as a PERMISSION card.",
  ask: "Ask for every command: a command that is not on the list comes to you as a PERMISSION card. The local git commands, and the install and checks of the Setup, are on the list by themselves.",
} as const;

/** The list's note while an entry is not ticked (spec §5.5). */
const PROPOSED_NOTE = "A proposed command grants nothing until you tick it.";

const isEntry = (value: unknown): value is AllowEntry =>
  typeof value === "object" && value !== null && "text" in value && "match" in value && "granted" in value && "source" in value;

/** "1 command", "3 commands". */
const commandsWord = (count: number): string => `${count} ${count === 1 ? "command" : "commands"}`;

/** The row of `rows` that is Setup row `row`. */
const rowOf = (rows: readonly ShownSetting[], row: "permissionMode" | "allowList"): ShownSetting | undefined =>
  rows.find((each) => (setupKeyOf(each.setting.key)?.row ?? mineKeyOf(each.setting.key)) === row);

/**
 * Settings › Repositories › Permissions (user-flow spec §5.5 PERMISSION, §7; board 3.11, Decisions D6, D9, D11): the
 * mode (Safe auto, or Ask for every command), and "Always allowed in <repo> · <n> commands": each entry with its chip
 * (its own source, Ruling R10: PROPOSED with a Tick, SET HERE, DEFAULT) and Remove, and "+ Add", where a typed entry is a
 * prefix. A proposed entry grants nothing until it is ticked; a removed DEFAULT entry stays, unticked, with a Tick that
 * brings it back (Ruling R24). Every change waits for Apply, as any Setup row, with Reset back one layer;
 * the permission card's "Edit the list" opens this page. A remote tab reads both (Ruling R2, spec §10 rule 7).
 */
export function PermissionsTab({ repo, rows, baseline, mine = [], onStage }: PermissionsTabProps) {
  const mode = rowOf(rows, "permissionMode");
  const list = rowOf(rows, "allowList");
  const ask = mode !== undefined && setupValueOf(mode.value) === "ask";
  return (
    <Stack data-part="permissions-rows">
      {mode === undefined ? null : <ModeRow shown={mode} onStage={onStage} />}
      {list === undefined ? null : <AllowListRow repo={repo} shown={list} ask={ask} baseline={baseline} mine={mine} onStage={onStage} />}
    </Stack>
  );
}

/** Whether the role may not change the row (a remote tab: `Setting.offer` with no values). */
const isReadOnly = (shown: ShownSetting): boolean => shown.setting.offer !== undefined && shown.setting.offer.values.length === 0;

function ModeRow({ shown, onStage }: { shown: ShownSetting; onStage: PermissionsTabProps["onStage"] }) {
  const { setting } = shown;
  const readOnly = isReadOnly(shown);
  const value = setupValueOf(shown.value) === "ask" ? "ask" : "safeAuto";
  return (
    <ShownSettingRow
      shown={shown}
      place="fill"
      hint={<p data-part="mode-line">{MODE_LINES[value]}</p>}
      {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
      {...(shown.followsDefault || readOnly ? {} : { onUseDefault: () => onStage(setting.key, null) })}
    >
      {readOnly ? (
        <ReadOnlyValue>{setting.show(shown.value)}</ReadOnlyValue>
      ) : (
        <Segmented
          label={setting.label}
          labelLook="hidden"
          tone={shown.tone === "staged" ? "staged" : "live"}
          value={value}
          options={MODES}
          data-setup-row="permissionMode"
          onValueChange={(next) => onStage(setting.key, stagedSetup(next))}
        />
      )}
    </ShownSettingRow>
  );
}

type AllowListRowProps = {
  repo: string;
  shown: ShownSetting;
  /** Whether the mode (staged, else live) is Ask: the baseline shows (D11); else no baseline entry does (Ruling R42). */
  ask: boolean;
  baseline: readonly AllowEntry[];
  mine: readonly AllowEntry[];
  onStage: PermissionsTabProps["onStage"];
};

/**
 * The list: the row's value is the list as stored (Ruling R43), which every edit changes and the doc writes back; the
 * rows are the list shown for it (`shownList`), each edit naming the shown entry.
 */
function AllowListRow({ repo, shown, ask, baseline, mine, onStage }: AllowListRowProps) {
  const { setting } = shown;
  const readOnly = isReadOnly(shown);
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const parse = (value: SettingValue): AllowEntry[] => {
    const raw = setupValueOf(value);
    return Array.isArray(raw) ? raw.filter(isEntry) : [];
  };
  const stored = parse(shown.value);
  const list = shownList(stored, ask ? "ask" : "safeAuto", baseline);
  // D16: an entry My defaults' list holds reads MY DEFAULT (the same command, its words and its match).
  const entries = allowEntries(list).map((entry, index) => {
    const own = list[index];
    return own !== undefined && own.granted && mine.some((each) => each.text === own.text && each.match === own.match) ? { ...entry, chip: "my default" as const, words: "My default" } : entry;
  });
  const stage = (next: readonly AllowEntry[]) => onStage(setting.key, stagedSetup(next));
  // A ticked prefix that names a runner grants nothing since R7 (`grants`): its row says so, and it is not counted.
  const granted = list.filter(grants).length;

  function add() {
    const why = entryRefusal(list, typed);
    setProblem(why);
    if (why === null) {
      stage(addedEntry(stored, typed));
      setTyped("");
    }
  }

  return (
    // Each entry says where it comes from, so the row has no chip of its own (`sourceAt="value"`).
    <ShownSettingRow
      shown={shown}
      label={`Always allowed in ${repo}`}
      place="under"
      sourceAt="value"
      {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
      {...(shown.followsDefault || readOnly ? {} : { onUseDefault: () => onStage(setting.key, null) })}
    >
      <Stack gap="normal" data-setup-row="allowList">
        <Label as="p" data-part="allow-count">{`${commandsWord(granted)} · these run without a card`}</Label>
        {entries.length === 0 ? (
          <p className="text-sm text-fg-muted" data-part="allow-empty">
            No command is on the list. Add one here, or press "Always allow" on a PERMISSION card.
          </p>
        ) : (
          <EntryList aria-label="Allowed commands">
            {list.map((own, index) => {
              const entry = entries[index];
              return entry === undefined ? null : (
                <EntryListRow
                  key={`${index}:${own.text}`}
                  entry={entry}
                  name={own.text}
                  readOnly={readOnly}
                  onTick={() => stage(tickedEntry(stored, own))}
                  onRemove={() => stage(removedEntry(stored, own))}
                />
              );
            })}
          </EntryList>
        )}
        {list.some((entry) => entry.source === "proposed" && !entry.granted) ? <p className="text-sm text-fg-muted">{PROPOSED_NOTE}</p> : null}
        {readOnly ? null : (
          <div className="border-t border-edge pt-2">
            <AddField
              label="Add a command"
              placeholder="A command, for example pnpm build"
              value={typed}
              onValueChange={(text) => {
                setTyped(text);
                setProblem(null);
              }}
              error={problem}
              button="Add"
              action="add-allowed"
              note="A typed command is a prefix: it lets every command that starts with these words run."
              onAdd={add}
            />
          </div>
        )}
      </Stack>
    </ShownSettingRow>
  );
}

type EntryListRowProps = {
  entry: ReturnType<typeof allowEntries>[number];
  /** The entry's own text, which names its buttons. */
  name: string;
  readOnly: boolean;
  onTick(): void;
  onRemove(): void;
};

/** One entry: its words, its chip, and (on the desktop) Tick while it grants nothing, and Remove while it changes something. */
function EntryListRow({ entry, name, readOnly, onTick, onRemove }: EntryListRowProps) {
  return (
    <EntryList.Item text={entry.text} data-entry={name}>
      <MonoChip.Source source={entry.chip}>{entry.words}</MonoChip.Source>
      {readOnly ? null : (
        <>
          {entry.mayTick ? (
            <Button variant="attention-secondary" aria-label={`Tick ${name}`} data-action="tick-entry" onClick={onTick}>
              Tick
            </Button>
          ) : null}
          {entry.mayRemove ? (
            <Button variant="dim" aria-label={`Remove ${name}`} data-action="remove-entry" onClick={onRemove}>
              Remove
            </Button>
          ) : null}
        </>
      )}
    </EntryList.Item>
  );
}
