import type { ReactNode } from "react";
import { questionRow } from "../model/questionColumn";
import type { StoredItem, StoredQuestion } from "../model/types";
import { ListRow } from "./ui/ListRow";

export type QuestionRowProps = {
  question: StoredQuestion;
  item: StoredItem | undefined;
  /** The Question just closed: its row folds in. */
  isFolding: boolean;
  /** The row is open to its card; kept above the row (`useQuestionMemory`). */
  expanded: boolean;
  onToggle(): void;
  /** The read-only card the row opens to (a closed `QuestionCard`). */
  children: ReactNode;
};

/**
 * An answered or dismissed Question as its one-line row: how it
 * closed, its subject and time, where it stands with Jarvis, and the answer cut to one line. A
 * press opens it to its read-only card and folds it again. Its toggle is `toggle-<id>`, where
 * the focus lands once the user's answer closed the card.
 */
export function QuestionRow({ question, item, isFolding, expanded, onToggle, children }: QuestionRowProps) {
  const row = questionRow(question, item);
  return (
    <ListRow expanded={expanded} onToggle={onToggle} folding={isFolding} kind={row.kind} data-testid={`row-${question.id}`}>
      <ListRow.Head
        id={`toggle-${question.id}`}
        data-action="expand"
        data-question={question.id}
        heading={row.heading}
        relay={row.relay}
        answer={row.answer}
      />
      <ListRow.Detail>{children}</ListRow.Detail>
    </ListRow>
  );
}
