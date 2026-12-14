import { useId, useRef, useState, type ReactNode } from "react";
import { RepoClones } from "./RepoClones";
import { refusalText } from "../model/reasked";
import {
  answeredStart,
  startAnswer,
  startFooter,
  type RateCardView,
  type RowPick,
  type RowPicks,
  type StartCardView,
  type StartFacts,
  type StartPress,
  type StartRowView,
} from "../model/startCard";
import { clockTime } from "../model/time";
import { awaitsAnswer } from "../model/types";
import { inboxAnswer } from "../model/inboxDocs";
import type { FlowId } from "../protocol/generated/FlowId";
import type { HostName } from "../protocol/generated/HostName";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Tier } from "../protocol/generated/Tier";
import { useReply } from "../hooks/useReply";
import { useWide } from "../hooks/useWide";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { Dialog } from "./ui/Dialog";
import { ChipSelect } from "./ui/ChipSelect";
import { Label } from "./ui/Label";
import { Banner } from "./ui/Banner";
import { Ink } from "./ui/Ink";
import { MonoChip } from "./ui/MonoChip";
import { StateChip } from "./ui/StateChip";
import { Switch } from "./ui/Switch";

/** The row's flow, model and machine as the card shows them: the user's pick, else the row's own. */
function shownOf(row: StartRowView, pick: RowPick | undefined): { tier: Tier | null; host: HostName | null; flow: FlowId } {
  return { tier: pick?.tier ?? row.tier, host: pick?.host ?? row.host, flow: pick?.flow ?? row.flowId };
}

/**
 * How the rows lie: `table`, board 4.4's one line per row under its seven captions, the card held wide over the main
 * area; `stacked`, two lines per row under the captions Item and Out, where the card has the Questions column's width
 * (a phone, an old gate, a loose Item's one row). The Reviews start card's (board R.2) have no chips: `reads`, one line
 * per PR under five captions, which fit the column on a desktop; `reads-stacked`, the PR and its title beside its read
 * and Out on a phone, which has no room for the author.
 */
type Layout = "table" | "stacked" | "reads" | "reads-stacked";

const CAPTIONS = {
  table: ["Item", "Title", "Flow", "Model", "Machine", "Size · risk", "Out"],
  stacked: ["Item", "Out"],
  reads: ["PR", "Title", "Author", "Read", "Out"],
  "reads-stacked": ["PR and title", "Read", "Out"],
} as const;

const GRIDS: Partial<Record<Layout, string>> = {
  table: "grid-cols-[auto_minmax(0,1fr)_auto_auto_auto_auto_auto]",
  reads: "grid-cols-[auto_minmax(0,1fr)_auto_auto_auto]",
  "reads-stacked": "grid-cols-[minmax(0,1fr)_auto_auto]",
};

/** A row of a grid layout: in the list's columns (`subgrid`), so the chips and switches line up. */
const GRID_ROW = "col-span-full grid grid-cols-subgrid items-center gap-y-0.5 border-t border-state-start-edge py-1.5";

/** How many of a Reviews card's rows show before "+ N more rows" (board R.2): a screen's worth on each width. */
const READS_SHOWN = { wide: 6, phone: 4 } as const;

/** The rows under their captions; a grid layout's rows take its columns (`subgrid`), so the chips and switches line up. */
function Rows({ layout, captions, children }: { layout: Layout; captions: boolean; children: ReactNode }) {
  const grid = GRIDS[layout];
  return (
    <ul aria-label="Start rows" className={grid === undefined ? "m-0 flex list-none flex-col p-0" : `m-0 grid list-none ${grid} gap-x-3 p-0`}>
      {captions ? (
        <li aria-hidden="true" className={grid === undefined ? "flex justify-between pb-1" : "col-span-full grid grid-cols-subgrid pb-1"}>
          {CAPTIONS[layout].map((caption) => (
            <Label key={caption}>{caption}</Label>
          ))}
        </li>
      ) : null}
      {children}
    </ul>
  );
}

type RowProps = {
  layout: Layout;
  row: StartRowView;
  pick: RowPick | undefined;
  leftOut: boolean;
  /** Its chips take a change: an open card that is not locked, not an old gate. */
  live: boolean;
  /** The Out cell: the switch (open), "left out" (answered), or nothing (a row in another batch). */
  out: ReactNode;
  /** The row names its Item and title: a batch's rows; a loose Item's one row is its card's title (P3-B A). */
  named: boolean;
  /** An old gate's row: it names no machine (the dispatch picks one at the start). */
  legacy: boolean;
  /** Try again on a machine whose clone of the row's repository failed (P5-R39); null where the HUD may not. */
  onCloneAgain: ((host: string) => void) | null;
  onPick(pick: RowPick): void;
};

/**
 * One row: the Item, its title, its flow, model and machine chips, its size and risk (a `data` or `guard` risk in the
 * board's risk tone), its Out cell, and under it a note, who has another person's issue (issue #12) and its marks (4a
 * M5: "follows PR #<n>" for a followed PR,
 * for which nothing starts now; "resumes on your message" for a row whose Start starts no Worker, Ruling R37; "plan
 * first" for an Item the planner takes before its Worker); in the table's columns,
 * or on two lines.
 */
function Row({ layout, row, pick, leftOut, live, out, named, legacy, onCloneAgain, onPick }: RowProps) {
  if (row.review) {
    return <ReadRow layout={layout} row={row} leftOut={leftOut} out={out} />;
  }
  const shown = shownOf(row, pick);
  const counted = row.inBatch === null;
  const note = !counted ? `in batch ${row.inBatch}: listed, not counted` : row.questionFirst ? "has a question for you first" : null;
  const number = <span className="font-mono text-sm">{row.number}</span>;
  const title = (
    <span className={layout === "table" ? "min-w-0 [overflow-wrap:anywhere]" : "min-w-0 flex-1 [overflow-wrap:anywhere]"} data-part="title">
      {row.title}
    </span>
  );
  const flow =
    live && row.flows.length > 1 ? (
      <ChipSelect
        aria-label={`Flow for ${row.number}`}
        tone="accent"
        data-part="flow"
        data-action="pick-flow"
        data-item={row.item}
        value={shown.flow}
        options={row.flows}
        onValueChange={(picked) => onPick({ ...pick, flow: picked })}
      />
    ) : (
      <MonoChip.Fact data-part="flow">{row.flows.find((each) => each.value === shown.flow)?.label ?? row.flow}</MonoChip.Fact>
    );
  const model =
    live && shown.tier !== null && row.tiers.length > 1 ? (
      <ChipSelect
        aria-label={`Model for ${row.number}`}
        data-action="pick-model"
        data-item={row.item}
        value={shown.tier}
        options={row.tiers}
        onValueChange={(tier) => onPick({ ...pick, tier })}
      />
    ) : (
      <MonoChip.Fact data-part="model">{shown.tier === null ? "not rated" : (row.tiers.find((each) => each.value === shown.tier)?.label ?? row.tierWords)}</MonoChip.Fact>
    );
  const machine = legacy ? null : live && shown.host !== null && row.hosts.length > 1 ? (
    <ChipSelect
      aria-label={`Machine for ${row.number}`}
      data-action="pick-machine"
      data-item={row.item}
      value={shown.host}
      options={row.hosts.map((host) => ({ value: host, label: host }))}
      onValueChange={(host) => onPick({ ...pick, host })}
    />
  ) : (
    <MonoChip.Fact data-part="machine">{shown.host ?? "no machine"}</MonoChip.Fact>
  );
  const risky = row.risk === "data" || row.risk === "guard";
  const size = (
    <span className={risky ? "text-xs text-risk" : "text-xs text-fg-muted"} data-part="size" data-risk={row.risk ?? undefined}>
      {row.sizeRisk ?? "not rated"}
    </span>
  );
  const noteText =
    note === null ? null : (
      <span className={counted ? "text-xs text-attention" : "text-xs text-fg-muted"} data-part="note">
        {note}
      </span>
    );
  // Issue #12: another person's issue names who has it; its claim asks before it adds the user.
  const assigned =
    row.assignedTo.length === 0 ? null : (
      <span className="text-xs text-fg-muted" data-part="assigned">
        {`assigned to ${row.assignedTo.join(", ")}`}
      </span>
    );
  const follows = row.follows === null ? null : <MonoChip.Fact data-part="follows">{`follows PR #${row.follows}`}</MonoChip.Fact>;
  const resumes = counted && row.resumes ? <MonoChip.Fact data-part="resumes">resumes on your message</MonoChip.Fact> : null;
  const planFirst =
    row.plansFirst ? (
      <span data-part="plan-first">
        <StateChip tone="plan">plan first</StateChip>
      </span>
    ) : null;
  // P5-R39: a row whose clone failed says where and why, with Try again, as Settings › Repositories › Machines does.
  const clones = row.failedClones.length === 0 ? null : <RepoClones clones={row.failedClones} onCloneAgain={onCloneAgain} />;
  const noteLine =
    noteText === null && follows === null && resumes === null && planFirst === null && assigned === null && clones === null ? null : (
      <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
        {follows}
        {resumes}
        {planFirst}
        {noteText}
        {assigned}
        {clones}
      </span>
    );
  const marks = { "data-item": row.item, "data-left-out": leftOut, "data-counted": counted };
  if (layout === "table") {
    // Each part in its column; the note under the row, from the title's column.
    return (
      <li {...marks} className={GRID_ROW}>
        {number}
        {title}
        {flow}
        {model}
        {machine ?? <span />}
        {size}
        <span className="flex justify-end">{out}</span>
        {noteLine === null ? null : <span className="col-start-2 col-end-[-1]">{noteLine}</span>}
      </li>
    );
  }
  return (
    <li {...marks} className="flex flex-col gap-1 border-t border-state-start-edge py-1.5">
      {named ? (
        <span className="flex min-h-11 items-center gap-2">
          {number}
          {title}
          {out}
        </span>
      ) : null}
      <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
        {flow}
        {model}
        {machine}
        {size}
      </span>
      {noteLine}
    </li>
  );
}

/**
 * A review item's row (board R.2): its PR, title and author, and its Out cell. Start reads the PR and starts no Worker,
 * so the row has no flow, model or machine to show or change.
 */
function ReadRow({ layout, row, leftOut, out }: Pick<RowProps, "layout" | "row" | "leftOut" | "out">) {
  const marks = { "data-item": row.item, "data-left-out": leftOut, "data-counted": row.inBatch === null };
  const number = (
    <span className="font-mono text-sm" data-part="number">
      {row.number}
    </span>
  );
  // Board R.2: a new read is the one that costs a model call, so only it wears the accent.
  const read = (
    <span className="text-xs">
      <Ink tone={row.read === "new" ? "progress" : "idle"} face="mono" data-part="read">
        {row.readWords}
      </Ink>
    </span>
  );
  if (layout === "reads") {
    return (
      <li {...marks} className={GRID_ROW}>
        {number}
        <span className="min-w-0 [overflow-wrap:anywhere]" data-part="title">
          {row.title}
        </span>
        <span className="text-xs text-fg-muted" data-part="author">
          {row.author}
        </span>
        {read}
        <span className="flex justify-end">{out}</span>
      </li>
    );
  }
  return (
    <li {...marks} className={`${GRID_ROW} min-h-11`}>
      <span className="min-w-0 [overflow-wrap:anywhere]">
        {number} · <span data-part="title">{row.title}</span>
      </span>
      {read}
      <span className="flex justify-end">{out}</span>
    </li>
  );
}

export type StartCardProps = QuestionCardProps & { card: StartCardView; facts: StartFacts };

/**
 * A start card (boards 4.4 and P3-B; D5, D14; P3's D11 lifted in P4): its head, "Start these N Items?", a row per Item
 * with a flow chip (the repository's flows), a model chip (the repository's floor to its ceiling) and a machine chip (the machines that hold
 * the clone) the user can change, its size and risk, a note when it has a question first, who has another person's
 * issue, its marks (a followed PR, plan first), and its Out switch; whose issues the batch takes and how many rows are
 * other people's (issue #12, gold when any is); the engine's note, the footer (how Start N starts: how many now, ask first, wait,
 * from the engine's `startsNow`), then Start N (every counted row), Start
 * selected (the rows not left out) and Not now. A loose Item's card has its one row, Start and Not now. Read-only once
 * answered: the chips it started on, the left-out rows marked.
 *
 * On a desktop (the wide breakpoint, Ruling R23) a batch's card is board 4.4's wide card: in the Questions column its
 * head, title and footer with Open and Not now (a refusal needs no row), Open holding it wide over the main area
 * (`Dialog` `card`, named by the card's own title), one table line per row.
 * On a phone it stays in the column, two lines per row; so do a loose Item's card and a batch's old gate (the migrated
 * `run-<k>`), which shows its plan, answers with its own options (Start selected and Not now carry the app specs'
 * `data-action="answer"` and `data-option` hooks) and whose chips cannot change.
 *
 * The Reviews start card (board R.2, "Read these N PRs?") shows the engine's note of the reads above its rows, a row per
 * PR with its author and no chip, and counts reads in its footer; it stays in the column on every width.
 */
export function StartCard({ question, card, facts, isEntering, answering, writable, send, now, onAnswered, onNotice, onCloneAgain = null }: StartCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  // The rows the user leaves out, and the chips the user changed, kept on the card until it closes.
  const [leftOut, setLeftOut] = useState<ReadonlySet<ItemId>>(() => new Set());
  const [picks, setPicks] = useState<RowPicks>(() => new Map());
  const isWide = useWide();
  const [isAllShown, setAllShown] = useState(false);
  const [isHeldWide, setHeldWide] = useState(false);
  const openRef = useRef<HTMLButtonElement>(null);
  const wideTitleId = useId();
  const answered = isOpen ? null : answeredStart(question, card);
  const shownOut = answered?.leftOut ?? leftOut;
  const shownPicks = answered?.picks ?? picks;
  const press = (which: StartPress) => void reply("Answer", () => startAnswer(question, card, which, leftOut, picks, now()));
  const leaveOut = (id: ItemId, out: boolean) =>
    setLeftOut((before) => {
      const next = new Set(before);
      if (out) {
        next.add(id);
      } else {
        next.delete(id);
      }
      return next;
    });
  // How Start N starts (the engine's `startsNow` per row, Ruling R22); only while the card is open.
  const footer = isOpen ? startFooter(card, facts) : null;
  const keptCount = card.rows.filter((row) => row.inBatch === null && !shownOut.has(row.item)).length;
  const isBatch = card.shape === "batch";
  // An old gate's options are the hook the app's specs press (`e2e-app/support.mjs` `answer`): Start selected is its Yes,
  // as it honours the switches (with none left out it is the plain Yes), Not now its No.
  const actionOf = (action: string, option: number) =>
    card.legacy ? { "data-action": "answer", "data-option": String(option), "data-question": question.id } : { "data-action": action, "data-question": question.id };
  const holdsWide = isWide && isBatch && !card.legacy;
  const head = (
    <>
      {/* Board R.2 names the time of the last Start, or none before the first: never the time it was asked. */}
      <Card.Head label={card.head} time={card.reads ? (card.place ?? "") : card.place || `asked ${clockTime(question.askedAt)}`} />
      <Card.Title>{card.title}</Card.Title>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
    </>
  );
  const answeredNote = !isOpen && question.answer ? <Card.Note>{`You answered: ${question.answer}`}</Card.Note> : null;
  // Issue #12: whose issues the batch takes, and how many rows are other people's (gold: the user decides).
  const assignees =
    card.assignees === null ? null : (
      <Card.Note tone={card.others > 0 ? "attention" : "plain"}>
        <span data-part="assignees">{card.assignees}</span>
      </Card.Note>
    );
  const relay = question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null;
  const note = card.note ? <Card.Evidence>{card.note}</Card.Evidence> : null;
  // Board R.2 cuts a long Reviews card to a screen's worth; a hidden row is still kept (or left out) and counted.
  const shownRows = card.reads && !isAllShown ? card.rows.slice(0, READS_SHOWN[isWide ? "wide" : "phone"]) : card.rows;
  const hidden = card.rows.length - shownRows.length;
  const body = (layout: Layout) => (
    <>
      {card.plan ? <Card.Draft>{card.plan}</Card.Draft> : null}
      {/* Board R.2: the counts of reads kept, by rule and new come before the rows they count. */}
      {card.reads ? note : null}
      {card.automatic === null ? null : (
        <Banner tone="progress" data-part="automatic">
          {card.automatic}
        </Banner>
      )}
      <Rows layout={layout} captions={isBatch}>
        {shownRows.map((row) => {
          const isOut = shownOut.has(row.item);
          const out = !isBatch || row.inBatch !== null ? null : isOpen ? (
            <Switch.Bare
              checked={isOut}
              disabled={isLocked}
              aria-label={`Leave out ${row.number}`}
              data-action="leave-out"
              onCheckedChange={(checked) => leaveOut(row.item, checked)}
            />
          ) : isOut ? (
            <StateChip tone="inactive">left out</StateChip>
          ) : null;
          return (
            <Row
              key={row.item}
              layout={layout}
              row={row}
              pick={shownPicks.get(row.item)}
              leftOut={isOut}
              live={isOpen && !isLocked && !card.legacy}
              out={out}
              named={isBatch}
              legacy={card.legacy}
              onCloneAgain={onCloneAgain === null || !writable ? null : (host) => onCloneAgain(facts.items.get(row.item)?.repo ?? "", host)}
              onPick={(pick) => setPicks((before) => new Map(before).set(row.item, pick))}
            />
          );
        })}
      </Rows>
      {hidden > 0 ? (
        <Card.Note>
          <Button variant="link" data-action="show-all-rows" onClick={() => setAllShown(true)}>
            {`+ ${hidden} more ${hidden === 1 ? "row" : "rows"}`}
          </Button>{" "}
          A row has no tier and no machine: a read is not a Worker start.
        </Card.Note>
      ) : null}
      {assignees}
      {card.reads ? null : note}
      {footer ? <Card.Note tone="attention">{footer}</Card.Note> : null}
      {isOpen ? (
        <Card.Actions>
          {isBatch ? (
            <>
              <Button variant="primary" data-action="start" data-question={question.id} disabled={isLocked || card.counted === 0} onClick={() => press("start")}>
                {`Start ${card.counted}`}
              </Button>
              <Button variant="attention-secondary" {...actionOf("start-selected", 0)} disabled={isLocked || keptCount === 0} onClick={() => press("start-selected")}>
                Start selected
              </Button>
            </>
          ) : (
            <Button variant="attention-primary" data-action="start" data-question={question.id} disabled={isLocked} onClick={() => press("start")}>
              Start
            </Button>
          )}
          <Button variant="dim" {...actionOf("not-now", 1)} disabled={isLocked} onClick={() => press("not-now")}>
            Not now
          </Button>
        </Card.Actions>
      ) : (
        answeredNote
      )}
      {relay}
    </>
  );
  if (!holdsWide) {
    return (
      <Card kind="start" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
        {head}
        {body(card.reads ? "reads-stacked" : "stacked")}
      </Card>
    );
  }
  return (
    <Card kind="start" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      {head}
      {assignees}
      {footer ? <Card.Note tone="attention">{footer}</Card.Note> : null}
      {isOpen ? null : answeredNote}
      <Card.Actions>
        <Button ref={openRef} variant={isOpen ? "attention-primary" : "secondary"} data-action="open-start-card" data-question={question.id} onClick={() => setHeldWide(true)}>
          {isOpen ? "Open" : "Show the rows"}
        </Button>
        {/* A refusal needs no row: one press, from the column. Start N and Start selected are the wide card's. */}
        {isOpen && !isHeldWide ? (
          <Button variant="dim" {...actionOf("not-now", 1)} disabled={isLocked} onClick={() => press("not-now")}>
            Not now
          </Button>
        ) : null}
      </Card.Actions>
      {relay}
      <Dialog open={isHeldWide} onClose={() => setHeldWide(false)} returnFocus={openRef} size="card" labelledBy={wideTitleId} data-part="start-card-wide" data-question={question.id}>
        <Dialog.Close onClose={() => setHeldWide(false)} />
        {/* Its rows only while held wide: the page holds one set of the card's controls. The card's own title names the dialog. */}
        {isHeldWide ? (
          <Card kind="start" entering={false} waits={isOpen} titleId={wideTitleId}>
            {head}
            {body(card.reads ? "reads" : "table")}
          </Card>
        ) : null}
      </Dialog>
    </Card>
  );
}

export type RateCardProps = QuestionCardProps & { card: RateCardView };

/**
 * Board 4.5's "Rate these N Items?" card: a source of more than ten Items asks before any rating (§5.4). Its head, the
 * engine's question, whose issues the batch takes (issue #12; the engine's why counts other people's), the why, then its options as buttons, the first (Rate) in gold; read-only once answered.
 */
export function RateCard({ question, card, isEntering, answering, writable, send, now, onAnswered, onNotice }: RateCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  return (
    <Card kind="start" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={card.head} time={card.place || `asked ${clockTime(question.askedAt)}`} />
      <Card.Title>{card.title}</Card.Title>
      {card.assignees === null ? null : (
        <Card.Note>
          <span data-part="assignees">{card.assignees}</span>
        </Card.Note>
      )}
      {card.evidence ? <Card.Evidence>{card.evidence}</Card.Evidence> : null}
      {isOpen ? (
        <Card.Actions>
          {card.options.map((option, index) => (
            <Button
              // An option is its place: two options may read the same.
              key={index}
              variant={index === 0 ? "attention-primary" : "dim"}
              data-action="answer"
              data-question={question.id}
              data-option={String(index)}
              disabled={isLocked}
              onClick={() => void reply("Answer", () => inboxAnswer(question, option, [], now()))}
            >
              {option}
            </Button>
          ))}
        </Card.Actions>
      ) : question.answer ? (
        <Card.Note>{`You answered: ${question.answer}`}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
