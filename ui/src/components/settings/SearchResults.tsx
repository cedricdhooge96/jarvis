import type { ShownSetting } from "../../model/settings/rows";
import type { SectionId, SectionRow } from "../../model/settings/sections";
import type { SettingKey } from "../../model/settings/settings";
import { searchHeading } from "../../model/settings/find";
import { Columns } from "../ui/Columns";
import { Dialog } from "../ui/Dialog";
import { Label } from "../ui/Label";
import { SectionLink } from "../ui/SectionNav";
import { ShownSettingLink } from "./ShownSettingRow";

export type SearchResultsProps = {
  /** What was typed, as the no-match line names it. */
  query: string;
  /** The settings `search` found, as their rows show them. */
  settings: readonly ShownSetting[];
  /** The rail's rows of the sections `search` found. */
  sections: readonly SectionRow[];
  /** Opens the setting's section with its row focused. */
  onOpen(key: SettingKey): void;
  onOpenSection(id: SectionId): void;
};

/**
 * Settings' Search (spec §6, S10): the sections found, as links, then the settings found, as the
 * same link rows Changed shows, with no Use default; a query that finds nothing says so. Nothing
 * here stages or sends: every row opens a section.
 */
export function SearchResults({ query, settings, sections, onOpen, onOpenSection }: SearchResultsProps) {
  return (
    <Dialog.Section look="page" title={searchHeading(query, settings.length, sections.length)} titleShown="always" data-part="search-results">
      {sections.length === 0 ? null : (
        <div className="flex flex-col gap-1.5">
          <Label as="p">SECTIONS</Label>
          <ul className="flex flex-col gap-2">
            {sections.map((row) => (
              <li key={row.id}>
                <SectionLink row={row} onOpen={onOpenSection} />
              </li>
            ))}
          </ul>
        </div>
      )}
      {settings.length === 0 ? null : (
        <div className="flex min-w-0 flex-col gap-1.5">
          <Label as="p">SETTINGS</Label>
          {/* The links side by side as the width grows (issue #60). */}
          <Columns look="rows">
            {settings.map((shown) => (
              <ShownSettingLink key={shown.setting.key} shown={shown} onOpen={() => onOpen(shown.setting.key)} />
            ))}
          </Columns>
        </div>
      )}
    </Dialog.Section>
  );
}
