import { Fragment } from "react";
import type { AgentsLine } from "../model/agents";
import type { ViewModel } from "../model/hud";

/**
 * Whether the usage line shows: once a usage window is read (D10). The agents count rides on it (issue #102: "next to
 * the usage numbers"); before the first reading the reactor keeps its counts line alone, as board 5.1 draws it.
 */
export function hasUsageLine(usage: ViewModel["usage"]): usage is NonNullable<ViewModel["usage"]> {
  return usage !== null;
}

/**
 * The usage line's words (D10, board 5.1): `5h <p>% · 7d <p>%`, each window its own span so a hot one reads red. The
 * caller places it: under the reactor on a desktop, in the folded hive's head on a phone (board 7.6), each with its
 * `AgentsCount` after it.
 */
export function UsageLine({ usage }: { usage: NonNullable<ViewModel["usage"]> }) {
  return usage.windows.map(({ key, used, isHot }, index) => (
    <Fragment key={key}>
      {index > 0 ? " · " : null}
      <span className={isHot ? "whitespace-nowrap text-danger" : "whitespace-nowrap"} data-window={key}>
        {`${key} ${used}%`}
      </span>
    </Fragment>
  ));
}

/**
 * `agents <running> of <limit>` (issue #102): the agents that run now against the ticked machines' agents at once, after
 * the usage. None while no machine takes agents (no limit to count against).
 */
export function AgentsCount({ agents }: { agents: AgentsLine }) {
  return agents.limit > 0 ? (
    <span className="whitespace-nowrap" data-part="agents">{`agents ${agents.running} of ${agents.limit}`}</span>
  ) : null;
}
