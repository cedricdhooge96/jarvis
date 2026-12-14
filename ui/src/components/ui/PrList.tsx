import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/**
 * Board R.1's PR lines: each PR's repository and number in the muted mono face, its title taking the room left, its
 * author muted at the end. A grid with the columns shared (`subgrid`), so the titles line up whatever the numbers' width.
 */
const list = recipe({ base: "m-0 grid list-none grid-cols-[auto_minmax(0,1fr)_auto] gap-x-2 gap-y-1 p-0 text-sm", variants: {}, defaults: {} });
const line = recipe({ base: "col-span-full grid grid-cols-subgrid items-baseline", variants: {}, defaults: {} });
const pr = recipe({ base: "font-mono text-xs text-fg-muted", variants: {}, defaults: {} });
const title = recipe({ base: "min-w-0 [overflow-wrap:anywhere]", variants: {}, defaults: {} });
const author = recipe({ base: "text-fg-muted", variants: {}, defaults: {} });

/** `key` names the PR uniquely (`owner/repo#n`): two owners may each have an `api #482`. */
export type PrLine = { key: string; pr: string; title: string; author: string };

export type PrListProps = Omit<ComponentProps<"ul">, "className" | "style" | "children"> & {
  /** Its PRs, in order: "api #482", its title, its author. */
  lines: readonly PrLine[];
  /** Each line's `data-part`. */
  linePart?: string;
};

export function PrList({ lines, linePart, ...ul }: PrListProps) {
  return (
    <ul {...ul} className={list()}>
      {lines.map((each) => (
        <li key={each.key} data-part={linePart} className={line()}>
          <span className={pr()}>{each.pr}</span>
          <span className={title()}>{each.title}</span>
          <span className={author()}>{each.author}</span>
        </li>
      ))}
    </ul>
  );
}
