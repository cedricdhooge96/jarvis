import { Fragment, useId, type CSSProperties } from "react";
import { reactorArcs, usageDash, type CustomProperties, type RingDash } from "../model/geometry";
import { clockTime } from "../model/time";
import type { AgentsLine, LineCounts } from "../model/agents";
import type { GroupCounts } from "../model/items";
import type { ReactorState, ViewModel } from "../model/hud";
import { updatedText } from "../model/updated";
import { AgentsCount, UsageLine, hasUsageLine } from "./UsageLine";

const NO_GROUPS: GroupCounts = { "needs-you": 0, working: 0, waits: 0, problem: 0, done: 0 };
const NO_LINE: LineCounts = { "needs-you": 0, working: 0, others: 0, waits: 0, problem: 0 };

/** A ring's dash as the custom properties `index.css` reads (`stroke-dasharray: var(--dash)`). */
function dashStyle({ dasharray, dashoffset }: RingDash): CSSProperties {
  const properties: CustomProperties = { "--dash": dasharray, "--offset": dashoffset };
  return properties as CSSProperties;
}

export type ReactorProps = {
  reactorState: ReactorState;
  /** How many cells each group holds (board 0.2 d). */
  groups: GroupCounts;
  /** The counts line's words (issue #102: "working" the agents that run). */
  line: LineCounts;
  /** The agents that run now against the limit (issue #102), after the usage. */
  agents: AgentsLine;
  /** How many Items merged today (`ViewModel.doneToday`), as of the snapshot. */
  doneToday: number;
  /** The account's usage windows (`workspace.usage`, D10); null with none read. */
  usage: ViewModel["usage"];
  /** When offline, the time of the last data the HUD holds: when its latest snapshot arrived, in ms. */
  lastData: number | null;
};

/**
 * The counts line and the ring's name (board 5.1): need you, working and waiting by cell (issue #102: working the cells
 * whose agent runs, every other cell in a step waiting); "on others" (issue #132: the PRs that wait for a reviewer or
 * CI, which are no agent that runs; on no design board, board 5.1 has the three counts) and blocked only above 0; then
 * the Items done today (`doneToday`), not every done cell the hive holds.
 */
function countsOf(line: LineCounts, doneToday: number): { key: string; text: string }[] {
  return [
    { key: "needs-you", text: `${line["needs-you"]} need you` },
    { key: "working", text: `${line.working} working` },
    ...(line.others > 0 ? [{ key: "others", text: `${line.others} on others` }] : []),
    { key: "waits", text: `${line.waits} waiting` },
    ...(line.problem > 0 ? [{ key: "problem", text: `${line.problem} blocked` }] : []),
    { key: "done", text: `${doneToday} done today` },
  ];
}

/**
 * The reactor (board 5.1): the tick ring, the two usage-window rings, the group arcs (board 0.2 d: who must act, the
 * warm needs-you arc breathing over its glow), the question triangle while a Question is open, and the core with how
 * many cells need you; under it the counts and the usage line `5h <p>% · 7d <p>%` (D10; on a phone the usage line is in the hive's head, board 7.6). It reads no clock.
 */
export function Reactor({ reactorState, groups, line, agents, doneToday, usage: readout, lastData }: ReactorProps) {
  const glow = useId();
  const booting = reactorState === "booting";
  const shown = booting ? NO_GROUPS : groups;
  const arcs = reactorArcs(shown);
  const updated = booting ? null : updatedText(lastData);
  const counts = countsOf(booting ? NO_LINE : line, booting ? 0 : doneToday);
  const usage = (key: "5h" | "7d") => readout?.windows.find((window) => window.key === key);
  const fiveHour = usage("5h");
  const sevenDay = usage("7d");
  return (
    <>
      {/*
        On a desktop the reactor is as wide as its column and leaves 300px of the column's height for what goes under it
        (the counts, the usage line and the selected Item's PR view, whole, at 1280x800 too). Under the batch chips
        (board 5.1) the chips' row is the air above it, so it drops its top margin.
      */}
      <div
        className="reactor relative mt-5 wide:in-data-chips:mt-0 aspect-square w-[min(480px,100%)] [container-type:inline-size] wide:w-[min(720px,100cqw,100cqh_-_300px)] wide:flex-none max-wide:order-6 max-wide:mx-auto max-wide:mt-0 max-wide:w-65"
        data-testid="reactor"
      >
        <svg className="block size-full" viewBox="0 0 480 480" role="img" aria-label={counts.map(({ text }) => text).join(", ")}>
          <defs>
            <filter id={glow} x="-50%" y="-50%" width="200%" height="200%">
              <feGaussianBlur stdDeviation="7" result="b" />
              <feMerge>
                <feMergeNode in="b" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>
          </defs>
          <circle className="housing" cx="240" cy="240" r="236" />
          <g className="usage" transform="rotate(-90 240 240)" fill="none">
            <circle className="usage-track" cx="240" cy="240" r="226.5" />
            <circle
              className={sevenDay?.isHot ? "usage-value is-hot" : "usage-value"}
              data-part="usage-7d"
              cx="240"
              cy="240"
              r="226.5"
              style={dashStyle(usageDash("7d", sevenDay?.used ?? 0))}
            />
            <circle className="usage-track five" cx="240" cy="240" r="222.5" />
            <circle
              className={fiveHour?.isHot ? "usage-value is-hot" : "usage-value"}
              data-part="usage-5h"
              cx="240"
              cy="240"
              r="222.5"
              style={dashStyle(usageDash("5h", fiveHour?.used ?? 0))}
            />
          </g>
          <circle className="ticks" cx="240" cy="240" r="232" strokeWidth="6" strokeDasharray="1 11" />
          <g className="arcs" transform="rotate(-90 240 240)" fill="none">
            {arcs.map(({ group, dash }) => (
              <Fragment key={group}>
                {group === "needs-you" ? (
                  <circle className="arc arc-glow" data-part="arc-needs-you-glow" cx="240" cy="240" r="214" style={dashStyle(dash)} />
                ) : null}
                <circle className={`arc arc-${group}`} data-part={`arc-${group}`} cx="240" cy="240" r="214" style={dashStyle(dash)} />
              </Fragment>
            ))}
          </g>
          <g className="tri">
            <polygon className="br question-tri" points="240,44 409.7,338 70.3,338" fill="none" strokeWidth="3" />
          </g>
          <g className="core">
            <polygon className="shell" points="240,70 387.2,325 92.8,325" strokeWidth="2" filter={`url(#${glow})`} />
            <polygon
              className="coil"
              points="240,100 361.2,310 118.8,310"
              fill="none"
              strokeWidth="14"
              strokeDasharray="16 6"
              opacity=".7"
            />
            <polygon className="hot" points="240,135 331,292.5 149,292.5" filter={`url(#${glow})`} />
          </g>
        </svg>
        <div className="core-text absolute inset-x-0 top-[45.42%] flex flex-col items-center font-mono">
          <Core reactorState={reactorState} needYou={shown["needs-you"]} lastData={lastData} />
        </div>
      </div>
      {/* The ring's name says the counts to assistive tech; this line says them to the eye, so it is hidden from it. 12px, as board 5.1's lines: five counts fit the 480px column of a 1440 window on one line. */}
      <p className="text-center font-mono text-xs/[inherit] tabular-nums max-wide:order-6" data-part="counts" aria-hidden="true">
        {/* Each number with its word, so a narrow line breaks between counts, never inside one. */}
        {counts.map(({ key, text }, index) => (
          <Fragment key={key}>
            {index > 0 ? " · " : null}
            <span className="whitespace-nowrap">{text}</span>
          </Fragment>
        ))}
        {/* On no design board: the time of the last snapshot, so a frozen page shows (issue #153). */}
        {updated === null ? null : (
          <Fragment>
            {" · "}
            <span className="whitespace-nowrap" data-part="updated">
              {updated}
            </span>
          </Fragment>
        )}
      </p>
      {!booting && hasUsageLine(readout) ? (
        // D10: `5h 64% · 7d 38%`, then issue #102's `agents 1 of 2`. A phone shows it in the folded hive's head instead (board 7.6, `Hive`).
        <p className="m-0 text-center font-mono text-xs/[inherit] tabular-nums max-wide:hidden" data-part="usage">
          <UsageLine usage={readout} />
          {agents.limit > 0 ? " · " : null}
          <AgentsCount agents={agents} />
        </p>
      ) : null}
    </>
  );
}

/**
 * The core's text: how many cells need you (board 5.1), BOOT before the first snapshot, and offline OFFLINE with the
 * time of the last data.
 */
function Core({ reactorState, needYou, lastData }: { reactorState: ReactorState; needYou: number; lastData: number | null }) {
  if (reactorState === "offline") {
    return (
      <span className="flex flex-col items-center text-[clamp(14px,3.4cqi,17px)] tracking-widest" data-testid="offline">
        <span>OFFLINE</span>
        {lastData === null ? null : <span>last data {clockTime(new Date(lastData).toISOString())}</span>}
      </span>
    );
  }
  if (reactorState === "booting") {
    return (
      <span className="text-[clamp(17px,6.25cqi,30px)] leading-none" data-testid="core">
        BOOT
      </span>
    );
  }
  return (
    <span className="flex flex-col items-center" data-testid="core">
      <span className="text-[clamp(17px,6.25cqi,30px)] leading-none tabular-nums">{needYou}</span>
      <span className="text-xs tracking-widest">NEED YOU</span>
    </span>
  );
}
