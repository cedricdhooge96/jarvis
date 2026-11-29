import type { ReactNode } from "react";
import { Button } from "./Button";
import { TextField } from "./TextField";

export type AddFieldProps = {
  /** The field's name, for assistive technology ("Add a command"). */
  label: string;
  placeholder: string;
  value: string;
  onValueChange(value: string): void;
  /** Why the typed text is refused; shown under the field. */
  error: string | null;
  /** The button's words ("Add", "Add command"). */
  button: string;
  /** Adds the typed text (the button, or Enter in the field). */
  onAdd(): void;
  /** What a typed text means, under the field; none by default. */
  note?: ReactNode;
  /** The caller's `data-action` for the button. */
  action: string;
  /** The caller's `data-field` for the field (the e2e harness's `repo-link`); none by default. */
  field?: string;
};

/**
 * A command typed in, with the button that adds it (the Permissions tab's "+ Add", the Review group's typed command):
 * a mono field that takes the rest of the line, its refusal and note under it, "Add" beside it (under it on a short
 * line). Enter adds. Nothing is staged until the text is added.
 */
export function AddField({ label, placeholder, value, onValueChange, error, button, onAdd, note, action, field }: AddFieldProps) {
  return (
    <div className="flex min-w-0 flex-wrap items-start gap-2" data-part="add-field">
      <div className="flex min-w-0 grow basis-60 flex-col gap-1">
        <TextField
          look="command"
          label={label}
          labelLook="hidden"
          placeholder={placeholder}
          value={value}
          error={error}
          spellCheck={false}
          autoComplete="off"
          data-field={field}
          onChange={(event) => onValueChange(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              onAdd();
            }
          }}
        />
        {note === undefined ? null : <p className="text-sm text-fg-muted">{note}</p>}
      </div>
      <Button data-action={action} onClick={onAdd}>
        {button}
      </Button>
    </div>
  );
}
