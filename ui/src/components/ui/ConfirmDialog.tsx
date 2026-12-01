import type { ComponentProps, ReactNode, RefObject } from "react";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

export type ConfirmDialogProps = Omit<ComponentProps<"dialog">, "className" | "style" | "open" | "onClose" | "ref" | "title" | "children"> & {
  /** Whether the question shows, as a modal over the page (and over the dialog it was asked from). */
  open: boolean;
  /** The question, which names the dialog: "Remove the machine box?". */
  title: string;
  /** What a yes does, under the question, when it needs saying ("2 Items go on as loose work."); none by default. */
  detail?: string;
  /** A choice that goes with the yes, under the detail and above the buttons: a `Switch` (Close's "Drop their open Questions", issue #14); none by default. */
  children?: ReactNode;
  /** The word on the button that says yes: "Remove", "Replace". */
  confirmLabel: string;
  /** `plain` (default): yes is the primary button; `danger`: yes destroys something (Discard, Remove, Revoke, Forget), so it wears the danger look. */
  tone?: "plain" | "danger";
  /** The words on the button that says no: "Cancel" by default, "Keep editing". */
  cancelLabel?: string;
  /** Yes: the caller acts and sets `open` false. */
  onConfirm(): void;
  /** No: Cancel or Escape; the caller sets `open` false. */
  onCancel(): void;
  /** What takes the focus back once the question closes. */
  returnFocus: RefObject<HTMLElement | null>;
};

/**
 * A yes or no question: the explicit variant of `Dialog` (not `Dialog isConfirm`). Its title, what a yes does when
 * it needs saying (`detail`), a choice that goes with the yes when it has one (`children`), then Cancel and the confirm button. It holds no form, so it can be asked from inside another dialog's
 * form (`Dialog.Body`, Ruling 17b). Escape is Cancel. The buttons carry `data-action` `cancel` and
 * `confirm`, the hooks the app's WebDriver specs click.
 */
export function ConfirmDialog({ open, title, detail, children, confirmLabel, tone = "plain", cancelLabel = "Cancel", onConfirm, onCancel, returnFocus, ...rest }: ConfirmDialogProps) {
  return (
    <Dialog open={open} onClose={onCancel} returnFocus={returnFocus} {...rest}>
      <Dialog.Body>
        <Dialog.Title>{title}</Dialog.Title>
        {detail === undefined ? null : <Dialog.Note data-part="confirm-detail">{detail}</Dialog.Note>}
        {children}
        <Dialog.Actions>
          <Button data-action="cancel" onClick={onCancel}>
            {cancelLabel}
          </Button>
          <Button variant={tone === "danger" ? "danger" : "primary"} data-action="confirm" onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </Dialog.Actions>
      </Dialog.Body>
    </Dialog>
  );
}
