import type { SshTestAnswer } from "../model/machines";
import { saysItClones, TEST_PASSED_NEXT, testVerdict, type HostTone } from "../model/machines";
import { Label } from "./ui/Label";
import { Pane } from "./ui/Pane";
import { ReasonList } from "./ui/ReasonList";

/**
 * A test step's row (boards 3.9, 3.10; parity M2): its name, its word, its detail, left-aligned and close together; a
 * long detail wraps in its own column after its word, never under the name (parity N4).
 */
const STEP_ROW = "grid min-w-0 grid-cols-[auto_auto_minmax(0,1fr)] items-baseline gap-x-2";

/** A test step's tone as its note's (`Pane.Note`): OK green, a warning gold, failed red. */
const STEP_NOTE = { success: "success", progress: "muted", attention: "attention", danger: "danger" } as const satisfies Record<HostTone, string>;

/**
 * A machine test's answer (spec §4.7, boards 3.9 and 3.10): its eight steps as they came back in two columns, each its
 * name in mono capitals, its word in its colour and its muted detail; its verdict, and board 3.10's second sentence on a
 * pass with no clones found; or why it did not run. Add SSH machine's and each Settings machine card's Test show it.
 */
export function TestSteps({ answer, name }: { answer: SshTestAnswer; name: string }) {
  const verdict = testVerdict(answer, name);
  return (
    <>
      {answer.reasons.length === 0 ? (
        <>
          <Pane.List columns="two" data-part="test-steps">
            {answer.steps.map(({ step, name: label, status, detail, tone }) => (
              <li key={step} className={STEP_ROW} data-part="test-step" data-step={step}>
                <Label>{label}</Label>
                <Pane.Note tone={STEP_NOTE[tone]}>{status}</Pane.Note>
                <Pane.Note tone="muted">{detail}</Pane.Note>
              </li>
            ))}
          </Pane.List>
          <Pane.Note tone={STEP_NOTE[verdict.tone]} data-part="test-verdict">
            {verdict.text}
          </Pane.Note>
          {saysItClones(answer) ? (
            <Pane.Note tone="muted" data-part="test-verdict-next">
              {TEST_PASSED_NEXT}
            </Pane.Note>
          ) : null}
        </>
      ) : null}
      <ReasonList reasons={answer.reasons} data-part="test-reasons" />
    </>
  );
}
