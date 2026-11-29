import type { Attach as AttachState } from "../hooks/useAttach";
import { Attach } from "./Attach";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { TextField } from "./ui/TextField";

/** The form's hooks: what it does, and the Question or Item it is for. */
export type TextFormHooks =
  | { "data-action": "answer-text"; "data-question": string }
  | { "data-action": "send-message"; "data-item": string };

export type TextFormProps = {
  hooks: TextFormHooks;
  /** The field's id: `answer-<question>`, `message-text`. */
  id: string;
  /** The field's name for assistive technology: "Free answer", "Message gh-101". */
  label: string;
  placeholder?: string;
  /** What is typed so far (a draft held above the form). */
  value: string;
  disabled: boolean;
  /** The scope's files: the paperclip in the field, the chips under it. */
  attach: AttachState;
  /** The paperclip's id: `attach-<question>`, `attach-message`. */
  clipId: string;
  /** What files waiting with nothing typed ask for ("Type an answer to send the attachments"). */
  emptyError: string;
  onChange(text: string): void;
  /** Sends the trimmed text with the files; empty text sends nothing. */
  onSend(text: string): void;
};

/**
 * A text field and Send in a form, shared by a Question's
 * free answer and a message to an Item's agent: the paperclip inside the field, Send after it, and
 * the chosen files and why one was refused under them. Pasted or dropped files join the chosen
 * ones; text still pastes and drops into the field. The value lives above the form (a draft), so
 * the field keeps it, its focus and its caret across snapshots.
 */
export function TextForm({ hooks, id, label, placeholder, value, disabled, attach, clipId, emptyError, onChange, onSend }: TextFormProps) {
  return (
    <Card.AnswerForm
      {...hooks}
      onSubmit={(event) => {
        event.preventDefault();
        const text = value.trim();
        if (text) {
          onSend(text);
        } else if (attach.pending.length > 0) {
          attach.showError(emptyError);
        }
      }}
    >
      <div className="flex gap-2">
        <TextField
          label={label}
          labelLook="hidden"
          id={id}
          name="answer"
          autoComplete="off"
          placeholder={placeholder}
          value={value}
          disabled={disabled}
          onChange={(event) => onChange(event.target.value)}
          box={{ "data-attach-scope": attach.scope, ...attach.dropProps, ...attach.pasteProps }}
        >
          <TextField.Adornment>
            <Attach.Clip attach={attach} id={clipId} inputPart="file-input" disabled={disabled} />
          </TextField.Adornment>
        </TextField>
        <Button variant="primary" type="submit" disabled={disabled}>
          Send
        </Button>
      </div>
      <Attach.Files attach={attach} />
    </Card.AnswerForm>
  );
}
