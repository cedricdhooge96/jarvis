import { useState } from "react";
import { inboxAnswer, inboxRequest } from "../model/inboxDocs";
import { refusalText } from "../model/reasked";
import { chipWords, NO_TESTS_LINE, testSetupRequest, TRUST_SENTENCE, type SetupCard as SetupCardModel } from "../model/setupCard";
import { clockTime } from "../model/time";
import { awaitsAnswer } from "../model/types";
import { useReply } from "../hooks/useReply";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { FactList } from "./ui/FactList";
import { MonoChip } from "./ui/MonoChip";
import { Together } from "./ui/Together";

export type SetupCardProps = QuestionCardProps & { card: SetupCardModel };

/** What the card says after its test setup went: the request is an Item to come. */
const ASKED = "Asked as an Item.";

/** How a row's value reads: the mono face (a path breaking at its separators), or none (muted) and no tests (gold) in the text's face. */
const VALUE_LOOKS = { code: { kind: "code", tone: "plain" }, path: { kind: "path", tone: "plain" }, none: { kind: "text", tone: "muted" }, attention: { kind: "text", tone: "attention" } } as const;

/**
 * The setup card (boards 3.5 and P1-A, Decision D1): a gold card in Needs you, its head `SETUP? · acme/api · 2 Items
 * wait`, the Question, the rows (each its label, value and source chip, `MonoChip.Source`), the gold no-tests line
 * with "Add a test setup as an Item" (a `request` doc of fixed words, once), what the engine read, and Looks right
 * then Edit, at the left. Looks right sends the first option as written; Edit sends nothing and opens Settings at the repository's
 * Setup (`onOpenSetup`): the engine keeps the card open either way. Any device may press Looks right (D4). Closed,
 * the card keeps its rows and says the answer taken.
 */
export function SetupCard({ question, card, isEntering, answering, writable, send, now, onAnswered, onNotice, onOpenSetup }: SetupCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  // The test setup's request went: the button stays pressed for this card (one press, one request).
  const [asked, setAsked] = useState(false);
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const options = question.kind === "choice" ? question.options : [];
  const [looksRight = "Looks right"] = options;
  return (
    <Card kind="setup" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={card.head} time={`asked ${clockTime(question.askedAt)}`} />
      <Card.Title>{card.title}</Card.Title>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
      <FactList look="marked" data-part="setup-rows">
        {card.rows.map((row) => (
          <FactList.Item
            key={row.label}
            term={row.label}
            {...VALUE_LOOKS[row.tone]}
            mark={<MonoChip.Source source={row.chip}>{chipWords(row)}</MonoChip.Source>}
          >
            {row.link === undefined ? (
              row.value
            ) : (
              <>
                {`${row.value} `}
                {/* The dot keeps to its link: a narrow card wraps them together, never a dot at a line's end. */}
                <Together>
                  {"· "}
                  <Button variant="link" aria-label={row.link.name} data-action="setup-link" data-tab={row.link.tab} onClick={() => onOpenSetup?.(card.repo, row.link?.tab)}>
                    {row.link.words}
                  </Button>
                </Together>
              </>
            )}
          </FactList.Item>
        ))}
      </FactList>
      {card.noTests ? <Card.Note tone="attention">{NO_TESTS_LINE}</Card.Note> : null}
      {card.noTests && isOpen ? (
        <Card.Actions data-part="add-test-setup-actions">
          <Button
            variant="attention-secondary"
            data-action="add-test-setup"
            disabled={isLocked || asked}
            // The doc names the repository too: the engine reads a text request's `repo` before its words.
            onClick={() => void reply("Request", () => ({ ...inboxRequest({ text: testSetupRequest(card.repo), now: now() }), repo: card.repo }), () => setAsked(true))}
          >
            Add a test setup as an Item
          </Button>
        </Card.Actions>
      ) : null}
      {asked ? <Card.Note>{ASKED}</Card.Note> : null}
      {card.evidence ? <Card.Evidence>{card.evidence}</Card.Evidence> : null}
      {card.trust ? <Card.Evidence data-part="trust-line">{TRUST_SENTENCE}</Card.Evidence> : null}
      {isOpen ? (
        // Decision D9 U3 B: at the left, Looks right first, as the MERGE? card and the other house cards.
        <Card.Actions data-part="setup-actions">
          {/* The option's place is the hook the app's specs press (`e2e-app/support.mjs` `answer`). */}
          <Button
            variant="attention-primary"
            data-action="answer"
            data-question={question.id}
            data-option="0"
            disabled={isLocked}
            onClick={() => void reply("Answer", () => inboxAnswer(question, looksRight, [], now()))}
          >
            Looks right
          </Button>
          <Button variant="dim" data-action="edit-setup" data-repo={card.repo} onClick={() => onOpenSetup?.(card.repo)}>
            Edit
          </Button>
        </Card.Actions>
      ) : question.answer ? (
        <Card.Note>{`You answered: ${question.answer}`}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
