import { useId, useState, type ReactNode } from "react";
import { FoldToggle } from "./FoldToggle";
import { recipe } from "./recipe";

/** The line a help's ? ends (a row's label, a section's lead): its words, then the ?, centred on the line. */
export const HELP_LINE = "flex min-w-0 items-center gap-1";

/** Help's words: muted body text, the width of what holds them. */
const helpText = recipe({ base: "col-span-full m-0 basis-full font-body text-sm text-fg-muted", variants: {}, defaults: {} });

/**
 * Press-to-open help (issue #6): a ? toggle named "About <about>" (`FoldToggle.Help`), and its words, which a click, a
 * tap, Enter or Space opens and folds. The words sit in the page where the caller puts them (under a row's control, a
 * section's lead, a step's heading), never in a layer over it, so a phone, which has no hover, reads them, and a
 * tooltip is never their only home. Shut, they are `hidden`, so the toggle's `aria-controls` always names them. With
 * no `words`, neither shows. The words are a string, or phrasing content of a few lines (`OptionRow.Why`'s reason over
 * its evidence): they sit in a `p`.
 */
export function useHelp(about: string, words: ReactNode): { toggle: ReactNode; text: ReactNode } {
  const id = useId();
  const [open, setOpen] = useState(false);
  if (words === undefined || words === null || words === "" || typeof words === "boolean") {
    return { toggle: null, text: null };
  }
  return {
    toggle: <FoldToggle.Help expanded={open} onToggle={() => setOpen((shown) => !shown)} label={`About ${about}`} controls={id} data-action="toggle-help" />,
    text: (
      <p id={id} hidden={!open} data-part="help" className={helpText()}>
        {words}
      </p>
    ),
  };
}
