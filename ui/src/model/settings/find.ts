/**
 * Settings' Changed from default and Search (spec §6, S9, S10): each finds settings, which the HUD
 * shows as link rows to their section, never a second control. Pure: no React, no transport.
 */
import type { Draft } from "./draft";
import { sectionsMatching, type SectionId } from "./sections";
import { settingsOf, type Setting } from "./settings";
import type { SettingsView } from "./view";
import { holdsEvery, queryWords } from "./words";

/**
 * The settings set off their default or staged (S9): a repository's rules, the Remote
 * HUD's toggle and port; never a whole flows layer, whose values have their own rows.
 */
export function changedFromDefault(view: SettingsView, draft: Draft): Setting[] {
  return settingsOf(view).filter((setting) => setting.whole !== true && (setting.source === "set" || draft.has(setting.key)));
}

/**
 * What a query finds, case-insensitive: the settings whose label, crumb or keywords have a word that
 * starts with each word of it (`holdsEvery`), and the
 * sections whose label or keywords do. An empty query finds nothing.
 */
export function search(view: SettingsView, query: string): { settings: Setting[]; sections: SectionId[] } {
  const words = queryWords(query);
  if (words.length === 0) {
    return { settings: [], sections: [] };
  }
  const settings = settingsOf(view).filter((setting) => setting.whole !== true && holdsEvery([setting.label, setting.crumb, ...setting.keywords], words));
  return { settings, sections: sectionsMatching(view, words) };
}

/** Search's heading: how many settings match the query, or that nothing does. */
export function searchHeading(query: string, settings: number, sections: number): string {
  const said = `"${query.trim()}"`;
  if (settings === 0 && sections === 0) {
    return `Nothing matches ${said}`;
  }
  return `${settings} ${settings === 1 ? "setting matches" : "settings match"} ${said}`;
}
