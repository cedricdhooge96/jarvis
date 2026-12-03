import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { envLine, MOVED_ROWS_LINK, pageOfSetupRow, setupKeyOf, setupValueOf, stagedSetup, STATUS_WORDS, storedSetupRefusal } from "../../model/settings/setupRows";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import { START_TIMEOUT } from "../../model/setupCard";
import type { SetupRow } from "../../protocol/generated/SetupRow";
import type { ShownSetting } from "../../model/settings/rows";
import { Button } from "../ui/Button";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { Pane } from "../ui/Pane";
import { Segmented } from "../ui/Segmented";
import { SettingRow } from "../ui/SettingRow";
import { TextArea } from "../ui/TextArea";
import { TextField } from "../ui/TextField";
import { ShownSettingRow } from "./ShownSettingRow";

export type SetupTabProps = {
  /** Its Setup rows as their rows show them, in the tab's order (`setupSettingsOf`). */
  rows: readonly ShownSetting[];
  /** Stages a row's value (its editor's, as JSON), or none for Reset; the Apply bar sends the repository's doc. */
  onStage(key: SettingKey, value: SettingValue): void;
  /** A line over the rows, where one applies: a proposal that waits for the user. */
  note: string | null;
  /** Opens the Flows tab, where the moved rows' steps edit them; none hides the link. */
  onOpenFlows?: () => void;
};

/**
 * Settings › Repositories › Setup (user-flow spec §5.3, §7; boards 3.11 and P1-T-B, Decision D2): one row per Setup
 * row but the two of the Permissions tab (`pageOfSetupRow`), each with its editor, its source chip at the line's end
 * (DEFAULT, FOUND, PROPOSED, SET HERE) and, where it is set here or staged, Reset (back one layer). A change waits for
 * Apply; an emptied optional row is none, set here. A remote tab sees the command rows as words, read only. The
 * step-shaped rows (merge, plan, your instructions, cherry-pick, design, hand-off, the Review step) and the five rules
 * moved into the flows in user-flow P4: a link under the rows opens the Flows tab, where their steps edit them.
 */
export function SetupTab({ rows, onStage, note, onOpenFlows }: SetupTabProps) {
  const here = rows.filter((each) => {
    const row = rowOf(each);
    return row === undefined || pageOfSetupRow(row) === "setup";
  });
  // One card: its rows share their columns, so every field ends on one edge (issue #5).
  return (
    <SettingRow.Grid data-part="setup-rows">
      {note === null ? null : (
        <Pane.Note tone="attention" data-part="setup-note">
          {note}
        </Pane.Note>
      )}
      {here.map((shown) => (
        <SetupRowOf key={shown.setting.key} shown={shown} onStage={onStage} />
      ))}
      {onOpenFlows === undefined ? null : (
        <div className="pt-2" data-part="moved-rows">
          <Button variant="link" data-action="open-flows" onClick={onOpenFlows}>
            {MOVED_ROWS_LINK}
          </Button>
        </div>
      )}
    </SettingRow.Grid>
  );
}

/** What an editor stages: its value, as JSON. */
type Stage = (value: unknown) => void;

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);
const textOf = (value: unknown): string => (typeof value === "string" ? value : typeof value === "number" ? String(value) : "");
const listText = (value: unknown, by: string): string => (Array.isArray(value) ? value.map(textOf).join(by) : textOf(value));

/** The Setup row a shown setting is. */
const rowOf = (shown: ShownSetting): SetupRow | undefined => setupKeyOf(shown.setting.key)?.row;

/** One Setup row: its editor (or its words, read only), its chip, and Reset where it is set here or staged. */
function SetupRowOf({ shown, onStage }: { shown: ShownSetting; onStage: SetupTabProps["onStage"] }) {
  const { setting } = shown;
  const row = setupKeyOf(setting.key)?.row;
  if (row === undefined) {
    return null;
  }
  const readOnly = setting.offer !== undefined && setting.offer.values.length === 0;
  const stage: Stage = (value) => onStage(setting.key, stagedSetup(value));
  const value = setupValueOf(shown.value);
  // A command stored before the engine refused a long dash (issue #11) reads as stored: the row says it needs a fix. A
  // staged value's refusal is the Apply bar's.
  const stored = shown.tone === "staged" ? null : storedSetupRefusal(row, value);
  return (
    <ShownSettingRow
      shown={shown}
      place="fill"
      sourceAt="end"
      {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
      {...(stored === null
        ? {}
        : {
            hint: (
              <Pane.Note tone="danger" data-part="stored-refusal">
                {`Needs a fix: ${stored}`}
              </Pane.Note>
            ),
          })}
      {...(shown.followsDefault || readOnly ? {} : { onUseDefault: () => onStage(setting.key, null) })}
    >
      {readOnly ? (
        <ReadOnlyValue data-setup-row={row}>{setting.show(shown.value)}</ReadOnlyValue>
      ) : (
        <Editor row={row} label={setting.label} value={value} tone={shown.tone === "staged" ? "staged" : "live"} stage={stage} />
      )}
    </ShownSettingRow>
  );
}

type EditorProps = { row: SetupRow; label: string; value: unknown; tone: "live" | "staged"; stage: Stage };

const REVIEWERS = [
  { value: "codeowners", label: "CODEOWNERS" },
  { value: "logins", label: "A list" },
  { value: "none", label: "None" },
] as const;

/** A row's editor, by its row. */
function Editor({ row, label, value, tone, stage }: EditorProps) {
  switch (row) {
    case "install":
    case "prTemplate":
    case "prTitlePattern":
    case "prFooter":
    case "branchPattern":
      return <OneLine label={label} value={value} stage={stage} row={row} />;
    case "checks":
    case "prTextChecks":
      return <LineList label={label} one="check" value={value} stage={stage} row={row} />;
    case "filesToCopy":
      return <LineList label={label} one="file" value={value} stage={stage} row={row} />;
    case "devServer":
      return <DevServerFields label={label} value={value} stage={stage} row={row} />;
    case "qaReady":
      return <QaReadyFields label={label} value={value} stage={stage} />;
    case "serverEnv":
      return <LineList label={label} one="value" value={Array.isArray(value) ? value.map(envLine) : value} stage={stage} row={row} />;
    case "qaPort":
      return <OneLine label={label} value={value} stage={stage} row={row} />;
    case "previewServer":
      return <PreviewServerFields label={label} value={value} stage={stage} />;
    case "reviewers":
      return <ReviewersEditor label={label} value={value} tone={tone} stage={stage} />;
    case "parts":
      return <PartsEditor value={value} stage={stage} />;
    case "board":
      return <BoardEditor value={value} stage={stage} />;
    // The Permissions tab (`PermissionsTab`) edits these rows, not this editor.
    case "permissionMode":
    case "allowList":
      return null;
  }
}

/** One command or path on one line; emptied, the row is none. */
function OneLine({ label, value, stage, row }: { label: string; value: unknown; stage: Stage; row: SetupRow }) {
  return <TextField look="line" label={label} labelLook="hidden" placeholder="none" data-setup-row={row} value={textOf(value)} onChange={(event) => stage(event.target.value)} />;
}

/**
 * A list, a field per entry (board P1-T-B's checks): Remove beside each, on its field's baseline and in the card's
 * action column, so its field ends where the card's other fields do (issue #5); "+ Add a <one>" under them.
 */
function LineList({ label, one, value, stage, row }: { label: string; one: string; value: unknown; stage: Stage; row: SetupRow }) {
  const list = Array.isArray(value) ? value.map(textOf) : [];
  const at = (index: number, text: string | null) => stage(text === null ? list.toSpliced(index, 1) : list.with(index, text));
  return (
    <SettingRow.Lines data-setup-row={row} data-list={label}>
      {list.map((text, index) => (
        // The list's own order is the entries' identity: a field's place, as the user sees it.
        <SettingRow.Line
          key={index}
          action={
            <Button variant="link" aria-label={`Remove ${one} ${index + 1}`} data-action={`remove-${one}`} onClick={() => at(index, null)}>
              Remove
            </Button>
          }
        >
          <TextField look="line" label={`${one[0]!.toUpperCase()}${one.slice(1)} ${index + 1}`} labelLook="hidden" value={text} onChange={(event) => at(index, event.target.value)} />
        </SettingRow.Line>
      ))}
      <div>
        <Button variant="link" data-action={`add-${one}`} onClick={() => stage([...list, ""])}>
          {`+ Add a ${one}`}
        </Button>
      </div>
    </SettingRow.Lines>
  );
}

/**
 * A QA readiness check (issue #84): the path and the status it answers side by side, then the saved session file and
 * the step that makes a new one. Every field emptied, the row is none.
 */
function QaReadyFields({ label, value, stage }: { label: string; value: unknown; stage: Stage }) {
  const check = isRecord(value) ? value : {};
  const session = isRecord(check["session"]) ? check["session"] : {};
  const fields = { path: textOf(check["path"]), status: textOf(check["status"]), file: textOf(session["file"]), renew: textOf(session["renew"]) };
  const staged = (next: Partial<typeof fields>) => {
    const all = { ...fields, ...next };
    stage({ path: all.path, status: all.status, session: { file: all.file, renew: all.renew } });
  };
  return (
    <div className="flex min-w-0 flex-wrap gap-2" data-setup-row="qaReady">
      <div className="flex min-w-0 grow-3 basis-60">
        <TextField look="line" label={`${label} path`} labelLook="hidden" placeholder="/api/me" value={fields.path} onChange={(event) => staged({ path: event.target.value })} />
      </div>
      <div className="flex min-w-0 grow basis-24">
        <TextField look="line" label={`${label} status`} labelLook="hidden" inputMode="numeric" placeholder="status" value={fields.status} onChange={(event) => staged({ status: event.target.value })} />
      </div>
      <div className="flex min-w-0 grow-3 basis-60">
        <TextField look="line" label={`${label} session file`} labelLook="hidden" placeholder="no saved session" value={fields.file} onChange={(event) => staged({ file: event.target.value })} />
      </div>
      <div className="flex min-w-0 grow-3 basis-60">
        <TextField look="line" label={`${label} step for a new session`} labelLook="hidden" placeholder="step for a new session" value={fields.renew} onChange={(event) => staged({ renew: event.target.value })} />
      </div>
    </div>
  );
}

/** A production preview (issue #85): its build command and its start command side by side. Both emptied, none. */
function PreviewServerFields({ label, value, stage }: { label: string; value: unknown; stage: Stage }) {
  const preview = isRecord(value) ? value : {};
  const fields = { build: textOf(preview["build"]), start: textOf(preview["start"]) };
  return (
    <div className="flex min-w-0 flex-wrap gap-2" data-setup-row="previewServer">
      <div className="flex min-w-0 grow-3 basis-60">
        <TextField look="line" label={`${label} build command`} labelLook="hidden" placeholder="build command" value={fields.build} onChange={(event) => stage({ ...fields, build: event.target.value })} />
      </div>
      <div className="flex min-w-0 grow-3 basis-60">
        <TextField look="line" label={`${label} start command`} labelLook="hidden" placeholder="start command" value={fields.start} onChange={(event) => stage({ ...fields, start: event.target.value })} />
      </div>
    </div>
  );
}

/** A start timeout as its field shows it: a number sent by the engine with its unit ("120 s"), a typed text as typed. */
const secondsText = (value: unknown): string => (typeof value === "number" ? `${value} s` : textOf(value));

/**
 * A dev server: its command, its port and its start timeout side by side (issue #9); command and port both emptied,
 * none. Each field keeps the others' values; a new port takes new Worker ports.
 */
function DevServerFields({ label, value, stage, row, what = label }: { label: string; value: unknown; stage: Stage; row?: SetupRow; what?: string }) {
  const server = isRecord(value) ? value : {};
  // Emptied of its command and its port, the server is none: its other fields go with them.
  const staged = (next: Record<string, unknown>) => stage(textOf(next["command"]).trim() === "" && textOf(next["port"]).trim() === "" ? { command: "", port: "" } : next);
  const withoutWorkerPorts = Object.fromEntries(Object.entries(server).filter(([key]) => key !== "workerPorts"));
  return (
    <div className="flex min-w-0 flex-wrap gap-2" data-setup-row={row}>
      <div className="flex min-w-0 grow-3 basis-60">
        <TextField
          look="line"
          label={`${what} command`}
          labelLook="hidden"
          placeholder="none"
          value={textOf(server["command"])}
          onChange={(event) => staged({ ...server, command: event.target.value, port: server["port"] ?? "" })}
        />
      </div>
      <div className="flex min-w-0 grow basis-24">
        <TextField
          look="line"
          label={`${what} port`}
          labelLook="hidden"
          inputMode="numeric"
          placeholder="port"
          value={textOf(server["port"])}
          onChange={(event) => staged({ ...withoutWorkerPorts, command: server["command"] ?? "", port: event.target.value })}
        />
      </div>
      <div className="flex min-w-0 grow basis-24">
        <TextField
          look="line"
          label={`${what} start timeout, in seconds`}
          labelLook="hidden"
          inputMode="numeric"
          placeholder={`${START_TIMEOUT.default} s`}
          // No server, no timeout: it waits for a command or a port.
          disabled={textOf(server["command"]).trim() === "" && textOf(server["port"]).trim() === ""}
          value={secondsText(server["startTimeoutSecs"])}
          onChange={(event) => staged({ ...server, command: server["command"] ?? "", port: server["port"] ?? "", startTimeoutSecs: event.target.value })}
        />
      </div>
    </div>
  );
}

function ReviewersEditor({ label, value, tone, stage }: { label: string; value: unknown; tone: "live" | "staged"; stage: Stage }) {
  const reviewers = isRecord(value) ? value : { kind: "codeowners" };
  const kind = REVIEWERS.find((each) => each.value === reviewers["kind"])?.value ?? "codeowners";
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <Segmented
        label={label}
        labelLook="hidden"
        tone={tone}
        value={kind}
        options={REVIEWERS}
        data-setup-row="reviewers"
        onValueChange={(next) => stage(next === "logins" ? { kind: next, logins: listText(reviewers["logins"], ", ") } : { kind: next })}
      />
      {kind === "logins" ? (
        <TextField
          look="line"
          label="Logins, between commas"
          labelLook="hidden"
          placeholder="Logins, between commas"
          value={listText(reviewers["logins"], ", ")}
          onChange={(event) => stage({ kind: "logins", logins: event.target.value })}
        />
      ) : null}
    </div>
  );
}

/** A monorepo's parts: each its folder, its checks (one a line) and its dev server; "+ Add a part". */
function PartsEditor({ value, stage }: { value: unknown; stage: Stage }) {
  const parts = Array.isArray(value) ? value.map((part) => (isRecord(part) ? part : {})) : [];
  const at = (index: number, part: Record<string, unknown> | null) => stage(part === null ? parts.toSpliced(index, 1) : parts.with(index, part));
  return (
    <div className="flex min-w-0 flex-col gap-3" data-setup-row="parts">
      {parts.map((part, index) => {
        const what = `Part ${index + 1}`;
        return (
          // The list's own order is the parts' identity: a part's place, as the user sees it.
          <Pane key={index} as="div" role="group" aria-label={what}>
            <div className="flex min-w-0 items-baseline gap-2">
              <TextField look="line" label={`${what} folder`} labelLook="hidden" placeholder="folder" value={textOf(part["path"])} onChange={(event) => at(index, { ...part, path: event.target.value })} />
              <Button variant="link" aria-label={`Remove part ${index + 1}`} data-action="remove-part" onClick={() => at(index, null)}>
                Remove
              </Button>
            </div>
            <TextArea
              look="field"
              label={`${what} checks, one a line`}
              rows={2}
              value={listText(part["checks"], "\n")}
              onChange={(event) => at(index, { ...part, checks: event.target.value })}
            />
            <DevServerFields label={`${what} dev server`} what={`${what} dev server`} value={part["devServer"] ?? null} stage={(server) => at(index, { ...part, devServer: server })} />
          </Pane>
        );
      })}
      <div>
        <Button variant="link" data-action="add-part" onClick={() => stage([...parts, { path: "", checks: [], devServer: null }])}>
          + Add a part
        </Button>
      </div>
    </div>
  );
}

/** The board: its four Status words (all four are sent, Ruling R20) and the fields a rating reads; all emptied, none. */
function BoardEditor({ value, stage }: { value: unknown; stage: Stage }) {
  const board = isRecord(value) ? value : {};
  const words = isRecord(board["words"]) ? board["words"] : {};
  const fields = listText(board["fields"], ", ");
  return (
    <div className="flex min-w-0 flex-col gap-2" data-setup-row="board">
      {/* Each caption over its field, the fields one under the other (a TextField renders the two as siblings). */}
      {STATUS_WORDS.map(({ key, label }) => (
        <TextField key={key} look="line" label={`Status ${label}`} placeholder="none" value={textOf(words[key])} onChange={(event) => stage({ words: { ...words, [key]: event.target.value }, fields })} />
      ))}
      <TextField look="line" label="Fields a rating reads, between commas" placeholder="none" value={fields} onChange={(event) => stage({ words, fields: event.target.value })} />
    </div>
  );
}
