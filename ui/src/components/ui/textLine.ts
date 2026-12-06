import { recipe } from "./recipe";

/**
 * A 14px line of prose in its tone, one recipe for the library's notes and errors: a pane's note
 * (`Pane.Note`), a dialog's note and error (`.dialog-note`, `.dialog-error`), a field's error and
 * a card's evidence (`.evidence`). `plain` keeps the parent's colour; `success` is a check that passed (a host test's step). `whenEmpty: "hidden"` hides a
 * line that says nothing (`:empty`, the start screen's `.start-status`). `size: "small"` is a 12px line under a
 * title (board 0.1's `.ev`, 14px on a phone).
 */
export const textLine = recipe({
  base: "",
  variants: {
    // `small`: board 0.1's `.ev` under a title (12px; 14px on a phone, as `TickCard.Note`).
    size: {
      normal: "text-sm/[inherit]",
      small: "text-xs max-wide:text-sm/[inherit]",
    },
    tone: {
      plain: "",
      muted: "text-fg-muted",
      danger: "text-danger",
      attention: "text-attention",
      success: "text-success",
    },
    whenEmpty: {
      shown: "",
      hidden: "empty:hidden",
    },
  },
  defaults: { size: "normal", tone: "plain", whenEmpty: "shown" },
});
