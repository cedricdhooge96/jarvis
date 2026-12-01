import { useEffect, useRef, useState } from "react";
import { ASK_WORDS } from "../model/ask";
import { awaitsAnswer } from "../model/types";
import { clockTime } from "../model/time";
import { inboxApproval } from "../model/inboxDocs";
import { mayChangeWhatRuns } from "../model/role";
import { allowedView, alwaysRefusal, ALWAYS_LABEL, ALWAYS_NOTE, SAFE_AUTO_LINE, type AllowedView } from "../model/permissionCard";
import { type PermissionCard as Permission } from "../model/questionCard";
import type { Decision } from "../protocol/generated/Decision";
import { useReply } from "../hooks/useReply";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { EntryList } from "./ui/EntryList";
import { FactList } from "./ui/FactList";
import { Label } from "./ui/Label";
import { MonoChip } from "./ui/MonoChip";
import { Pane } from "./ui/Pane";
import { PathText } from "./ui/PathText";
import { TextArea } from "./ui/TextArea";

export type PermissionCardProps = QuestionCardProps & { card: Permission };

/** Board 5.10's line under the buttons: why the card is there. */
const HELD = "The agent tool's safety check held this command. Nothing runs until you answer.";

/** The line under the buttons of a card on a call Jarvis cannot read (Rulings R32, R42): it names a call, not a command. */
const UNREAD = "Jarvis cannot read the call this agent waits on. Nothing runs until you answer.";

/** What the pane says while the repository's list is empty. */
const NO_ENTRIES = "No command is allowed here yet.";

/** The key of the Always field's text among the drafts kept above the cards (the Question's own id is the plan card's). */
const alwaysKey = (id: string) => `always:${id}`;

/** Board 5.10's pane under the card: the repository's allow list, each entry with its chip, and the way to edit it. */
function AllowedPane({ view, onEdit }: { view: AllowedView; onEdit: (() => void) | undefined }) {
  return (
    <Pane aria-label={view.heading} data-part="allowed">
      <div className="flex items-center justify-between gap-3">
        <Label tone="accent" as="p">
          {view.heading}
        </Label>
        {onEdit ? (
          <Button variant="link" data-action="edit-permissions" onClick={onEdit}>
            Edit the list
          </Button>
        ) : null}
      </div>
      {view.entries.length > 0 ? (
        <EntryList aria-label="Allowed commands">
          {view.entries.map((entry) => (
            <EntryList.Item key={entry.text} text={entry.text} data-entry={entry.text}>
              <MonoChip.Source source={entry.chip}>{entry.words}</MonoChip.Source>
            </EntryList.Item>
          ))}
        </EntryList>
      ) : (
        <Pane.Note tone="muted">{NO_ENTRIES}</Pane.Note>
      )}
    </Pane>
  );
}

/**
 * A worker's permission prompt: its own card, not a Question (board 5.10). Its head names the agent and the repository,
 * the title the tool ("asks to run a command", "to edit <path>"); the call's bare target whole in a selectable code box
 * (Ruling R11: none for a web search or an MCP tool), the reason, where it runs and a directory the approval opens (each folder with its home as "~", breaking at its
 * slashes); then Allow, a red Deny and, when the call has an `always` text and this is the desktop, or a remote tab while
 * the desktop's switch "Paired devices can change commands and instructions" is on (issue #10; off, a remote device may
 * Allow or Deny, never Always: spec §10 rule 7), "Always allow in this repository". That opens the field (decision
 * D6): it starts with the whole command, and the user cuts words from the end for a wider rule; "Allow and add" is
 * refused unless the text is a word prefix of the command (`alwaysRefusal`, the engine's rule), and Back closes the
 * field. A call with no rule (a glob write) says that Allow runs the agent in safe auto until its next step (D12). A
 * call Jarvis cannot read (Ruling R32) has no tool and no command: its title is the engine's reason, which says so,
 * and it has Allow and Deny only.
 * Under the open card the pane lists the repository's allow list, with "Edit the list" to its Permissions tab. No
 * card sends the user to a terminal.
 * Closed (opened from its row), it says the decision instead, and the paired device it came from (`via`); a prompt
 * dismissed before that change still reads "Answered in a terminal".
 */
export function PermissionCard({ question, card, item, repos, role, gateway = null, isEntering, drafts, answering, writable, send, now, onAnswered, onNotice, onOpenPermissions }: PermissionCardProps) {
  const { isSending, reply } = useReply({
    lock: answering,
    id: question.id,
    send,
    onNotice,
    onAnswered() {
      drafts.clear(alwaysKey(question.id));
      onAnswered();
    },
  });
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const repo = item?.repo ?? null;
  const label = [ASK_WORDS.permission, card.agent, repo].filter(Boolean).join(" · ");
  // The Always field: a text kept above the card shows it open again (the card moved or came back).
  const typed = drafts.get(alwaysKey(question.id));
  const [isAdding, setAdding] = useState(typed !== undefined);
  const field = useRef<HTMLTextAreaElement>(null);
  const focusesField = useRef(false);
  useEffect(() => {
    if (isAdding && focusesField.current) {
      focusesField.current = false;
      field.current?.focus();
    }
  }, [isAdding]);
  const offersAlways = isOpen && card.always !== null && mayChangeWhatRuns(role, gateway);
  const text = typed ?? card.always ?? "";
  const refusal = alwaysRefusal(text, card.always ?? "");
  const pane = isOpen ? allowedView(repos, repo) : null;

  const decide = (decision: Decision) =>
    void reply(decision === "allow" ? "Allow" : "Deny", () => inboxApproval(question, decision, now()));
  const allowAndAdd = () => {
    if (refusal === null) {
      void reply("Allow", () => inboxApproval(question, "allow", now(), text));
    }
  };

  return (
    <>
      <Card kind={card.ask} entering={isEntering} waits={isOpen} data-testid={`question-${card.id}`}>
        <Card.Head label={label} time={`asked ${clockTime(question.askedAt)}`} />
        <Card.Title>{card.title}</Card.Title>
        {card.command === "" ? null : <Card.Command aria-label={card.tool === "Bash" ? "Command" : `${card.tool} input`}>{card.command}</Card.Command>}
        {card.reason || card.cwd || card.addDir ? (
          <FactList look="rows">
            {card.reason ? (
              <FactList.Item term="Reason">
                <span>{card.reason}</span>
              </FactList.Item>
            ) : null}
            {card.cwd ? (
              <FactList.Item term="In">
                <PathText>{card.cwd}</PathText>
              </FactList.Item>
            ) : null}
            {card.addDir ? (
              <FactList.Item term="Also opens">
                <PathText>{card.addDir}</PathText> (outside the worktree)
              </FactList.Item>
            ) : null}
          </FactList>
        ) : null}
        {/* A card on a call Jarvis cannot read says safe auto in its own text (Ruling R32). */}
        {isOpen && card.rule === null && !card.unread ? <Card.Note tone="attention">{SAFE_AUTO_LINE}</Card.Note> : null}
        {offersAlways && isAdding ? (
          <Card.Box aria-label="Always allow in this repository" data-part="always">
            <TextArea
              ref={field}
              look="command"
              label={ALWAYS_LABEL}
              value={text}
              error={refusal}
              disabled={isLocked}
              data-action="always-text"
              onChange={(event) => drafts.set(alwaysKey(question.id), event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  allowAndAdd();
                }
              }}
            />
            <Card.Evidence>{ALWAYS_NOTE}</Card.Evidence>
            <Card.Actions data-part="always-actions">
              <Button variant="attention-primary" data-action="always-add" data-question={card.id} disabled={isLocked || refusal !== null} onClick={allowAndAdd}>
                Allow and add
              </Button>
              <Button
                variant="dim"
                data-action="always-back"
                disabled={isSending}
                onClick={() => {
                  drafts.clear(alwaysKey(question.id));
                  setAdding(false);
                }}
              >
                Back
              </Button>
            </Card.Actions>
          </Card.Box>
        ) : isOpen ? (
          <>
            <Card.Actions>
              <Button
                variant="primary"
                id={`allow-${card.id}`}
                data-action="approve"
                data-decision="allow"
                data-question={card.id}
                disabled={isLocked}
                onClick={() => decide("allow")}
              >
                Allow
              </Button>
              <Button
                variant="danger"
                id={`deny-${card.id}`}
                data-action="approve"
                data-decision="deny"
                data-question={card.id}
                disabled={isLocked}
                onClick={() => decide("deny")}
              >
                Deny
              </Button>
            </Card.Actions>
            {offersAlways ? (
              <Card.Actions data-part="always-open">
                <Button
                  variant="attention-secondary"
                  data-action="always-open"
                  data-question={card.id}
                  disabled={isLocked}
                  onClick={() => {
                    focusesField.current = true;
                    drafts.set(alwaysKey(question.id), card.always ?? "");
                    setAdding(true);
                  }}
                >
                  Always allow in this repository
                </Button>
              </Card.Actions>
            ) : null}
            <Card.Evidence>{card.unread ? UNREAD : HELD}</Card.Evidence>
          </>
        ) : (
          <Card.Decision>
            {question.status === "dismissed"
              ? "Answered in a terminal"
              : `You ${question.decision === "allow" ? "allowed" : "denied"} it ${clockTime(question.answeredAt)}${question.via ? ` (remote: ${question.via})` : ""}`}
          </Card.Decision>
        )}
        {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
      </Card>
      {pane ? <AllowedPane view={pane} onEdit={onOpenPermissions ? () => onOpenPermissions(pane.repo) : undefined} /> : null}
    </>
  );
}
