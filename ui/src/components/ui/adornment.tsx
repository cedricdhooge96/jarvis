import type { ComponentProps, ReactNode } from "react";

/**
 * The one slot inside a field's box (the paperclip), shared by `TextField.Adornment` and
 * `TextArea.Adornment`. It adds no element of its own: the control is a child of the
 * box itself (`.field > .clip`, `.text-field > .clip`), so its host field places it, inline after
 * a text input, or at a multi-line field's bottom right over its resize grip.
 */
export function Adornment({ children }: { children: ReactNode }) {
  return children;
}

/**
 * What the box around a field and its adornment takes: the attach scope it stands for and the
 * paste and drag handlers that hand it files.
 */
export type FieldBoxProps = Pick<ComponentProps<"div">, "onPaste" | "onDragOver" | "onDrop"> & {
  "data-attach-scope"?: string;
};
