import type { ComponentProps } from "react";

export type PathTextProps = Omit<ComponentProps<"span">, "className" | "style" | "children"> & {
  /** The folder, as the model words it (`homeShort`: "~/…"). */
  children: string;
};

/** Each name and the "/" after it: one box on the line, so the line breaks between names only. */
const NAME = "inline-block max-w-full";

/**
 * A folder in running text (board 5.10's "In ~/Repositories/api/.claude/worktrees/gh-15"): mono, and the line breaks
 * after a "/" only: each name with its slash is one inline box (no break at a hyphen, never "workt/rees"). A name
 * wider than the whole line still wraps inside its box, so nothing runs out of the card.
 */
export function PathText({ children, ...span }: PathTextProps) {
  const names = children.split(/(?<=\/)/);
  return (
    <span {...span} className="font-mono">
      {names.map((name, index) => (
        <span key={index} className={NAME}>
          {name}
        </span>
      ))}
    </span>
  );
}
