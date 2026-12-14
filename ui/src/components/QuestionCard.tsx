import { ASK_WORDS } from "../model/ask";
import { rateCardOf, startCardOf, type StartFacts } from "../model/startCard";
import { awaitsAnswer, type StoredItem, type StoredQuestion } from "../model/types";
import { clockTime } from "../model/time";
import { isQaCard, questionCard, roundWords } from "../model/questionCard";
import { isLaneCard } from "../model/laneCard";
import { mergeCard } from "../model/mergeCard";
import { cleanUpCard } from "../model/cleanUpCard";
import { disputeCard } from "../model/disputeCard";
import { splitCard } from "../model/splitCard";
import { setupCard } from "../model/setupCard";
import { itemTypeLabel } from "../model/messages";
import { itemHead, questionSubject } from "../model/questionColumn";
import type { Flows } from "../model/planFirst";
import { isBrainstorm, ONE_AT_A_TIME } from "../model/brainstorm";
import { itemFlow } from "../model/flowChoice";
import type { Role } from "../model/role";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { HostView } from "../protocol/generated/HostView";
import type { ItemId } from "../protocol/generated/ItemId";
import type { RepoView } from "../protocol/generated/RepoView";
import type { Drafts } from "../hooks/useDrafts";
import type { QuestionMemory } from "../hooks/useQuestionMemory";
import type { SendLock } from "../hooks/useSendLock";
import { ChoiceCard } from "./ChoiceCard";
import { CleanUpCard } from "./CleanUpCard";
import { DesignCard } from "./DesignCard";
import { DisputeFacts } from "./DisputeFacts";
import { SplitFacts } from "./SplitFacts";
import { DraftCard } from "./DraftCard";
import { FlowFileCard } from "./FlowFileCard";
import { Links } from "./Links";
import { LaneCard } from "./LaneCard";
import { MergeCard } from "./MergeCard";
import { PermissionCard } from "./PermissionCard";
import { PlanCard } from "./PlanCard";
import { AnsweredQaCard, QaCard } from "./QaCard";
import { ReportCard } from "./ReportCard";
import { ReviewCard } from "./ReviewCard";
import type { Send } from "./send";
import { SetupCard } from "./SetupCard";
import type { SetupTarget } from "../model/setupCard";
import { RateCard, StartCard } from "./StartCard";
import { Card } from "./ui/Card";
import { Pane } from "./ui/Pane";

export type QuestionCardProps = {
  question: StoredQuestion;
  item: StoredItem | undefined;
  /** Every Item of the board by id: a start card's rows name their Items' numbers. */
  items: ReadonlyMap<ItemId, StoredItem>;
  /**
   * What a start card reads beyond the Items and the hosts: the workspace's batches (a card's name and repositories),
   * the provider's words for a class, the inbox (each repository's model bounds) and the Items planned first; none by
   * default.
   */
  startFacts?: Omit<StartFacts, "items" | "hosts">;
  /** The snapshot's hosts: a QA card's link takes the QA address of its Worker's host (`qaLink`); a start card's machines. */
  hosts: readonly HostView[];
  /** The connected repositories with their Setup: a permission card's pane lists its repository's allow list. */
  repos: readonly RepoView[];
  /** Each repository's flows (the snapshot's): a plan card shows the fields of its Item's flow (boards 5.4, 5.5); none: Feature's. */
  flows?: Flows;
  /** The HUD's role: a remote client's QA card says when its link opens only on the desktop (`qaOpen`). */
  role: Role;
  /**
   * The desktop's switch "Paired devices can change commands and instructions" (issue #10): on, a remote tab's
   * permission card offers ALWAYS ALLOW too (`mayChangeWhatRuns`); none before the first snapshot.
   */
  gateway?: Pick<GatewayView, "devicesChangeWhatRuns"> | null;
  /** "Question 2 of 3": its place among the open Questions, permission prompts left out; the focus queue's card, its place in the queue. */
  position: number;
  total: number;
  /**
   * The focus queue's one card (issue #13): how many Items the queue's cards are about ("QUESTION 1 of 87 · 39 Items"),
   * and its Skip for now, which puts the card at the queue's end (none while it is the only card). None: any other card.
   */
  queue?: { items: number; onSkip: (() => void) | null } | null;
  isEntering: boolean;
  /** Whether the card shows its Item's tldr and links: the Item panel shows them for the selected Item. */
  showsTldr: boolean;
  /** The free answers typed so far, kept above the cards. */
  drafts: Drafts;
  /** What the user did on the cards (QA marks, the open test, the terminal, Copied), kept above them. */
  memory: QuestionMemory;
  /** The Questions whose reply is on its way, kept above the cards: a card that comes back stays locked. */
  answering: SendLock;
  /** Whether the HUD can write: a card that cannot is locked. */
  writable: boolean;
  send: Send;
  now(): number;
  /** The reply went through. */
  onAnswered(): void;
  /**
   * Whether this page's own press asked the card, true once: APPROVE n's confirm card takes the focus only then, never
   * when another tab or device asked it, or when it shows again. None: it never takes the focus.
   */
  claimFocus?: () => boolean;
  /** "I need to clarify" went through: the card stays, waiting for the user. */
  onClarified(): void;
  onNotice(text: string | null): void;
  /** Try again of a start-card row's failed clone (`repo.clone`, P5-R39); none where the role may not (a remote client). */
  onCloneAgain?: ((repo: string, host: string) => void) | null;
  /** A setup card's Edit: Settings opens at that repository's Setup (`setupEditTarget`); none where no Settings opens. */
  onOpenSetup?(repo: string, tab?: SetupTarget["tab"]): void;
  /** A permission card's "Edit the list": Settings opens at that repository's Permissions tab (`permissionsEditTarget`); none where no Settings opens. */
  onOpenPermissions?(repo: string): void;
  /** Puts a text on the clipboard: a REPORT card's Copy as text; the page's clipboard by default (`copyText`). */
  copy?(text: string): Promise<void>;
};

/** "39 Items", "1 Item": the Items of the focus queue's cards. */
function queueItemsWords(items: number): string {
  return `${String(items)} ${items === 1 ? "Item" : "Items"}`;
}

/** No Item planned first: a start card's facts when the caller names none. */
const NONE_PLANNED_FIRST: ReadonlySet<ItemId> = new Set();

/** What a waiting Question's card says: the user answered "I need to clarify" and Jarvis holds its Item for them. */
const WAITING_WORDS = "waiting for you";

/**
 * A Question as its card:
 * a permission prompt, a QA plan, a MERGE? card (a merge ask with its facts, `MergeCard`), a clean-up card (with its
 * facts, `CleanUpCard`), a setup card (with its rows, `SetupCard`), or a plain card whose body is the options and the free answer
 * (`ChoiceCard`); a `plan` Question is the Plan card of board 5.2 (`PlanCard`), an issue draft board 4.2's (`DraftCard`). A waiting Question (the user
 * needs to clarify) says so under its head and still takes an answer. A closed Question, opened
 * from its row, is the same card read-only (an answered QA plan, `AnsweredQaCard`). Without the removed `.delay` line.
 * A start card (a batch's, a loose Item's, a batch's old gate) is `StartCard` (boards 4.4 and P3-B), and the "Rate
 * these N Items?" card `RateCard` (board 4.5). The Ask me card (D10, `<item>-ask-<step number>-<k>`, `acme-demo-15-ask-8-1`) is
 * today's gold confirm with the engine's options; the failure card (D11, `fail-<item>-<k>`) today's gold choice, its step
 * in the title and its reason on board 5.14's red blocked line under it (D23); neither takes a free answer or "I need to
 * clarify" (Ruling R10). A Research Item's REPORT is `ReportCard` (board 5.6), a Brainstorm Item's DESIGN `DesignCard`
 * (board 5.7); a Brainstorm Item's question is the plain card, its head naming the flow and its foot "One question at
 * a time." (board 5.7), an approach's note under its name (`ChoiceCard`), no "I need to clarify" (R17). A dispute card
 * (issue #31) is the plain gold card with the disputed finding and the worker's reason over its options
 * (`DisputeFacts`), each option over its example, and the free answer; no "I need to clarify". A split card (issue #37)
 * is the plain gold card with the sub-issue its Yes makes (its title, who has it) and the text it copies over its options
 * (`SplitFacts`). A Review card (the Review desk, board R.5) is `ReviewCard`, APPROVE n's confirm card (board R.7)
 * `LaneCard`.
 */
export function QuestionCard(props: QuestionCardProps) {
  if (props.question.kind === "review") {
    return <ReviewCard {...props} question={props.question} />;
  }
  if (isLaneCard(props.question)) {
    return <LaneCard {...props} question={props.question} />;
  }
  if (props.question.kind === "draft") {
    return <DraftCard {...props} question={props.question} />;
  }
  if (props.question.kind === "flowFile") {
    return <FlowFileCard {...props} question={props.question} />;
  }
  if (props.question.kind === "report") {
    return <ReportCard {...props} question={props.question} />;
  }
  if (props.question.kind === "design") {
    return <DesignCard {...props} question={props.question} />;
  }
  const facts: StartFacts = { batches: {}, classes: null, inbox: [], plansFirst: NONE_PLANNED_FIRST, ...props.startFacts, items: props.items, hosts: props.hosts, repos: props.repos };
  const start = startCardOf(props.question, facts);
  if (start) {
    return <StartCard {...props} card={start} facts={facts} />;
  }
  const rate = rateCardOf(props.question, facts);
  if (rate) {
    return <RateCard {...props} card={rate} />;
  }
  const card = questionCard(props.question);
  if (card.kind === "permission") {
    return <PermissionCard {...props} card={card} />;
  }
  if (card.kind === "plan") {
    // The card of a `plan` Question is the Plan card; no other Question has this kind.
    return props.question.kind === "plan" ? <PlanCard {...props} question={props.question} /> : null;
  }
  if (isQaCard(card)) {
    return awaitsAnswer(props.question) ? <QaCard {...props} card={card} /> : <AnsweredQaCard {...props} card={card} />;
  }
  // A merge ask from an engine before protocol 6 carries no facts: it stays the plain card below.
  const merge = mergeCard(props.question, props.item);
  if (merge) {
    return <MergeCard {...props} card={merge} />;
  }
  // So does a clean-up card: with no facts it stays the plain card, its raw evidence and free answer.
  const cleanUp = cleanUpCard(props.question, props.item);
  if (cleanUp) {
    return <CleanUpCard {...props} card={cleanUp} />;
  }
  // So does a setup card from before protocol 7, which has no rows.
  const setup = setupCard(props.question, props.items.values(), facts.inbox);
  if (setup) {
    return <SetupCard {...props} card={setup} />;
  }
  const { question, item, position, total, isEntering, showsTldr } = props;
  const isOpen = awaitsAnswer(question);
  // A Brainstorm Item's question (board 5.7): its head names the flow and the Item's title, and it asks one question at a time.
  const brainstorm = item !== undefined && isBrainstorm(itemFlow(props.flows ?? {}, item));
  // The head's first word is the kind's, its cell's word (R17): "QUESTION 2 of 3", "START?", "PLAN"; the plain-word
  // cards (board 5.13) are gold questions with a word of their own: "STRONGER MODEL?", "USAGE".
  const word = card.head ?? ASK_WORDS[card.ask];
  // The plain-word cards carry no count of the open questions: they name their Item as the plan card does (D13 U4 B).
  // A design pick names its round from round 2 on, as a QA plan does (issue #3).
  // The focus queue's card counts the queue's Items too (issue #13): "QUESTION 1 of 87 · 39 Items".
  const counted = !isOpen || total <= 1 ? word : `${word} ${position} of ${total}${props.queue ? ` · ${queueItemsWords(props.queue.items)}` : ""}`;
  const head = card.head
    ? itemHead(word, question, item)
    : `${counted} · ${brainstorm && item ? `Brainstorm · ${item.title}` : questionSubject(question, item)}${roundWords(card.round)}`;
  // Issue #31: a dispute card's finding and the worker's reason, over its options.
  const dispute = disputeCard(question);
  // Issue #37: a split card's sub-issue, its title and the text it copies, over its options.
  const split = splitCard(question);
  // A Question carries no tldr or links of its own: the card shows its Item's (Ruling 38).
  const tldr = item?.tldr ?? "";
  const links = item?.links ?? [];
  return (
    <Card kind={card.ask} entering={isEntering} waits={isOpen} data-testid={`question-${card.id}`}>
      <Card.Head label={head} time={`asked ${clockTime(question.askedAt)}`} />
      {question.status === "waiting" ? <Card.Status status="waiting">{WAITING_WORDS}</Card.Status> : null}
      <Card.Title>{card.title}</Card.Title>
      {"reason" in card && card.reason !== undefined ? <Card.Reason>{card.reason}</Card.Reason> : null}
      {dispute ? <DisputeFacts card={dispute} /> : null}
      {split ? <SplitFacts card={split} /> : null}
      {showsTldr && (tldr || links.length > 0) ? (
        <Pane as="div">
          <Pane.Label>{item ? itemTypeLabel(item) : "ISSUE"}</Pane.Label>
          {tldr ? <p>{tldr}</p> : null}
          <Links links={links} />
        </Pane>
      ) : null}
      <ChoiceCard {...props} card={card} />
      {brainstorm && isOpen ? <Card.Evidence>{ONE_AT_A_TIME}</Card.Evidence> : null}
    </Card>
  );
}
