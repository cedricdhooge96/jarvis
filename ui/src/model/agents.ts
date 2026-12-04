/*
 * The agents that run now (issue #102): the counts line's "working" and "agents <running> of <limit>" beside the usage
 * count the cells whose agent runs (`Hex.runsAgent`: WORKING by the Item's Worker or Agent, `cellState`'s rule 6), so the
 * number of WORKING cells is the number of agents that run. That rule shows WORKING only while the engine did not read
 * the Item's session idle (`itemViews[id].session`: a turn that ended or was cut at the usage limit leaves the session
 * alive and the Worker `working` in the store); a session the engine has not read goes by the stored state.
 */
import type { HostView } from "../protocol/generated/HostView";
import { cellGroup } from "./cell";
import type { Hex } from "./hex";
import type { GroupCounts } from "./items";

/** The agents that run now and how many may run at once on the ticked machines. */
export type AgentsLine = { running: number; limit: number };

/**
 * "agents <running> of <limit>": the cells whose agent runs, against the agents at once of every machine agents may run
 * on (issue #35: a machine's agents at once is the one limit).
 */
export function agentsLine(cells: readonly Pick<Hex, "runsAgent">[], hosts: readonly Pick<HostView, "settings">[]): AgentsLine {
  return {
    running: cells.filter((cell) => cell.runsAgent).length,
    limit: hosts.filter((host) => host.settings.agents).reduce((sum, host) => sum + host.settings.agentsAtOnce, 0),
  };
}

/**
 * The counts line's words (board 5.1): need you, working, waiting and blocked; the done count is the day's. `others` is
 * issue #132's: the Items whose wait is on others (a reviewer, CI), none of them an agent that runs.
 */
export type LineCounts = Pick<GroupCounts, "needs-you" | "working" | "waits" | "problem"> & { others: number };

/**
 * The counts line of `cells` (issue #102): "working" counts the cells whose agent runs (`Hex.runsAgent`); every other
 * cell of the working group (STARTING, Jarvis's checks, publish and review, a PR on Jarvis's CI) waits, so the line
 * says how many agents run, not how many Items are in a step. A cell ON OTHERS (a reviewer's or CI's move) is neither:
 * it has its own count (issue #132), and so has a cell WAITING FOR a reviewer (issue #128's word for the same wait), so
 * "15 working" never hides 13 PRs that wait for a person. The arcs keep the
 * cells' groups (`groupCounts`).
 */
export function lineCounts(cells: readonly Pick<Hex, "label" | "runsAgent">[]): LineCounts {
  const counts: LineCounts = { "needs-you": 0, working: 0, others: 0, waits: 0, problem: 0 };
  for (const cell of cells) {
    const group = cellGroup(cell.label);
    if (cell.label === "ON OTHERS" || cell.label === "WAITING FOR") {
      counts.others += 1;
    } else if (group === "working") {
      counts[cell.runsAgent ? "working" : "waits"] += 1;
    } else if (group !== "none" && group !== "done") {
      counts[group] += 1;
    }
  }
  return counts;
}
