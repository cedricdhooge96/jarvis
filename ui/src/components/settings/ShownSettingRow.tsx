import { use, type ReactNode } from "react";
import { settingElementId, sourceMark, type ShownSetting } from "../../model/settings/rows";
import { MonoChip } from "../ui/MonoChip";
import { changedByWords } from "../../model/remoteChanges";
import { SettingRow, type SettingRowProps } from "../ui/SettingRow";
import { LandedSetting } from "./landed";

export type ShownSettingRowProps = {
  shown: ShownSetting;
  /** The `[data-source-of]` hook its source words carry (a repository rule's key); none by default. */
  sourceOf?: string;
  /** Use default (a Setup row's Reset): offered by the caller only where it applies. */
  onUseDefault?(): void;
  /** Where the control goes (`SettingRow`'s `place`): the line's end by default. */
  place?: Extract<SettingRowProps, { children: unknown }>["place"];
  /** What the row adds after its source or staged words, " · " first (the Remote HUD's listener and port lines); none by default. */
  note?: ReactNode;
  /** Muted lines about this setting, inside its row under the control (`SettingRow`'s `hint`); none by default. */
  hint?: ReactNode;
  /**
   * Where a Setup row's source chip goes: at the line's end (`end`, the default), or not here (`value`: the caller
   * puts it directly after the value it marks, as the Merge row does when its two values come from different sources),
   * or on the head's line before a control placed under it (`head`), shown only while nothing is staged, so the head
   * says its source once: the chip, or STAGED in the mark line.
   */
  sourceAt?: "end" | "value" | "head";
  /** The row's name where it is not the setting's own label (the Permissions tab's "Always allowed in acme/demo"); the setting's label by default. */
  label?: string;
  /**
   * Where a setting with no Setup origin says where its value comes from while nothing is staged: in its mark line's
   * words (`line`, the default), or as a chip at the line's end (`chip`: DEFAULT or SET HERE, board 5.16's usage rules).
   */
  sourceLook?: "line" | "chip";
  /** The section's own control. */
  children: ReactNode;
};

/**
 * One staged setting's row in a section: a `SettingRow` with its element id (`settingElementId`),
 * focusable by a script alone (`tabIndex={-1}`: a Changed or Search link moves the focus to it), and
 * its mark: "default", or "set here" (a rule names its default), each in a `[data-source-of]`
 * span with the bare words; or, while staged, "STAGED · was <old>" (in short where the setting has short words, its
 * whole words then the tooltip: "was 3 checks", issue #5) and, when the live value moved
 * since, "changed elsewhere: now <value>" (the staged value stays, Review Focus 2). The row a
 * Changed or Search link just opened (`LandedSetting`) is marked as landed. A `note` follows the
 * mark's words. A Setup row (its setting has an `origin`) shows its source as a chip at the line's end
 * (DEFAULT, FOUND, PROPOSED, SET HERE: `MonoChip.Source`) and its way back is Reset, one layer; any other row does so
 * with `sourceLook="chip"` (DEFAULT or SET HERE), its way back Use default.
 */
export function ShownSettingRow({ shown, sourceOf, onUseDefault, place, note, hint, sourceAt = "end", label, sourceLook = "line", children }: ShownSettingRowProps) {
  const { setting, tone: shownTone, wasMark, elsewhere } = shown;
  const landed = use(LandedSetting) === setting.key;
  const source = sourceMark(shown);
  // A cap's mark claims no default (M6): its tone is the source mark's, muted.
  const tone = shownTone === "staged" ? "staged" : source.tone;
  // A Setup row says where its value comes from in its chip at the line's end (board P1-T-B), so its mark line is
  // empty until it is staged; Reset goes back one layer.
  const { origin } = setting;
  // Issue #10: who changed it last from a paired device, after the row's own note.
  const changed =
    setting.changedBy === undefined ? undefined : <span data-part="changed-from">{changedByWords(setting.changedBy)}</span>;
  const notes =
    changed === undefined || note === undefined ? (note ?? changed) : (
      <>
        {note}
        {" · "}
        {changed}
      </>
    );
  const words =
    tone === "staged" ? (
      <>
        {"STAGED · was "}
        {/* A cut value's whole words in its tooltip, as a file chip's name; the Apply bar's line says them too. */}
        <span title={wasMark === null || wasMark.short === wasMark.whole ? undefined : wasMark.whole}>{wasMark?.short}</span>
        {elsewhere === null ? null : ` · changed elsewhere: now ${elsewhere}`}
      </>
    ) : origin !== undefined || sourceLook === "chip" ? null : (
      <>
        <span data-source-of={sourceOf}>{source.words}</span>
        {tone === "set" && sourceOf !== undefined ? ` · default: ${setting.show(setting.fallback)}` : null}
      </>
    );
  const mark =
    notes === undefined || words === null ? (
      (notes ?? words)
    ) : (
      <>
        {words}
        {" · "}
        {notes}
      </>
    );
  return (
    <SettingRow
      id={settingElementId(setting.key)}
      tabIndex={-1}
      landed={landed}
      label={label ?? setting.label}
      mark={mark}
      tone={tone}
      place={place}
      hint={hint}
      // Its help (issue #6): what it does, when Jarvis uses it, an example; the model's (`Setting.help`).
      help={setting.help}
      {...(origin === undefined
        ? {}
        : {
            back: "layer",
            ...(sourceAt === "end" ? { aside: <MonoChip.Source source={origin.source}>{origin.words}</MonoChip.Source> } : {}),
            ...(sourceAt === "head" && tone !== "staged" ? { aside: <MonoChip.Source source={origin.source}>{origin.words}</MonoChip.Source>, asideAt: "head" as const } : {}),
          })}
      {...(origin === undefined && sourceLook === "chip"
        ? // Board 5.16's usage rules: on the phone the chip sits right of the rule's name, the controls under (D17 U6 A).
          { aside: <MonoChip.Source source={source.tone === "set" ? "set here" : "default"}>{source.tone === "set" ? "Set here" : "Default"}</MonoChip.Source>, asideAt: "name" as const }
        : {})}
      {...(onUseDefault === undefined ? {} : { onUseDefault })}
    >
      {children}
    </SettingRow>
  );
}

export type ShownSettingLinkProps = {
  shown: ShownSetting;
  /** Opens the setting's section with its row focused. */
  onOpen(): void;
  /** Use default: offered by the caller only where it applies (Changed). */
  onUseDefault?(): void;
};

/**
 * A link to one setting (Changed and Search, spec S10): a link `SettingRow`
 * (`data-setting-link="<key>"`) with its crumb, its label and its value (`ShownSetting.line`: old →
 * staged while staged), never a second copy of its control.
 */
export function ShownSettingLink({ shown, onOpen, onUseDefault }: ShownSettingLinkProps) {
  const { setting, tone, line } = shown;
  return (
    <SettingRow
      data-setting-link={setting.key}
      crumb={setting.crumb}
      label={setting.label}
      mark={line}
      tone={tone}
      {...(setting.origin === undefined ? {} : { back: "layer" as const })}
      onOpen={onOpen}
      {...(onUseDefault === undefined ? {} : { onUseDefault })}
    />
  );
}
