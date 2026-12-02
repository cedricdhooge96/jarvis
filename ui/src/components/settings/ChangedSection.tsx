import type { ShownSetting } from "../../model/settings/rows";
import type { SettingKey } from "../../model/settings/settings";
import { CHANGED_LEAD, CHANGED_NOTE } from "../../model/settings/sections";
import { Columns } from "../ui/Columns";
import { Dialog } from "../ui/Dialog";
import { ShownSettingLink } from "./ShownSettingRow";

export type ChangedSectionProps = {
  /** The settings off their default or staged (`changedFromDefault`), as their rows show them. */
  settings: readonly ShownSetting[];
  /** Opens the setting's section with its row focused. */
  onOpen(key: SettingKey): void;
  /** Stages none for the setting, as its section's Use default does: the Apply bar sends it. */
  onUseDefault(key: SettingKey): void;
};

/**
 * Settings' Changed from default (spec §6, S9, S10): a link to each setting off its default or
 * staged, with its value and, where it does not follow the default already, Use default. Nothing
 * here sends: a link opens the setting, Use default stages.
 */
export function ChangedSection({ settings, onOpen, onUseDefault }: ChangedSectionProps) {
  return (
    <Dialog.Section look="page" title="Changed from default" lead={CHANGED_LEAD} data-part="changed">
      {settings.length === 0 ? (
        <Dialog.Note>Every setting is at its default.</Dialog.Note>
      ) : (
        // The links side by side as the width grows (issue #60): Changed can list a hundred settings.
        <Columns look="rows">
          {settings.map((shown) => (
            <ShownSettingLink
              key={shown.setting.key}
              shown={shown}
              onOpen={() => onOpen(shown.setting.key)}
              {...(shown.linkUseDefault ? { onUseDefault: () => onUseDefault(shown.setting.key) } : {})}
            />
          ))}
        </Columns>
      )}
      <Dialog.Note>{CHANGED_NOTE}</Dialog.Note>
    </Dialog.Section>
  );
}
