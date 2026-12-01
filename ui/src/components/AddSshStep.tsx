import type { RefObject } from "react";
import type { SshAddStep as SshAddState } from "../hooks/useSshAdd";
import { aliasOf, isTesting, mayAdd } from "../model/machines";
import { Button } from "./ui/Button";
import { Pane } from "./ui/Pane";
import { TextField } from "./ui/TextField";
import { TestSteps } from "./TestSteps";

export type AddSshStepProps = {
  step: SshAddState;
  aliasRef: RefObject<HTMLInputElement | null>;
  onAdd(): void;
  onCancel(): void;
};

/**
 * Add SSH machine (spec §4.7, board 3.10), Settings' Machines' second step and the first launch's Test and add (user-flow P5 Task 7): an alias and Test, its steps as they came
 * back in two columns, its verdict, and Add, open only for the alias whose test passed and no edit
 * since (`SshAdd`); Cancel drops it all. Test stays pressed and keeps the focus while it works:
 * `aria-disabled`, not `disabled`, as a first upload can take minutes. It is no toggle, so it says
 * `aria-pressed` only then. Add does the same while its `hosts.set` is in flight, and the field
 * holds still, so a refusal hands all three back as they were.
 */
export function AddSshStep({ step, aliasRef, onAdd, onCancel }: AddSshStepProps) {
  const { add } = step;
  const alias = aliasOf(add);
  const testing = isTesting(add);
  const { answer } = add;

  return (
    <Pane as="div" data-part="add-ssh">
      <TextField
        ref={aliasRef}
        label="SSH alias"
        typing="verbatim"
        placeholder="a Host of your ssh config"
        value={add.text}
        readOnly={add.adding}
        data-part="ssh-alias"
        onChange={(event) => step.edit(event.currentTarget.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            // Enter sends the field at once, a host edit being an action (spec S2); no default with it, so a form put around it would not submit.
            event.preventDefault();
            void step.test();
          }
        }}
      />
      {testing ? (
        <Pane.Note tone="muted" role="status" data-part="test-working">
          {`Testing ${alias}. A first upload of the helper can take minutes.`}
        </Pane.Note>
      ) : null}
      {answer === null ? null : <TestSteps answer={answer} name={alias} />}
      <Pane.Actions>
        <Button data-action="test-ssh" disabled={alias === ""} aria-disabled={testing || add.adding} aria-pressed={testing ? true : undefined} onClick={() => void step.test()}>
          {testing ? "Testing…" : answer === null ? "Test" : "Test again"}
        </Button>
        <Button variant="primary" data-action="add-ssh" disabled={!mayAdd(add)} aria-disabled={add.adding} onClick={onAdd}>
          {alias === "" ? "Add" : `Add ${alias}`}
        </Button>
        <Button data-action="cancel-add-ssh" onClick={onCancel}>
          Cancel
        </Button>
      </Pane.Actions>
    </Pane>
  );
}
