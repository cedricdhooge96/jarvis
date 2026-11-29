import type { ComponentProps } from "react";

export type ReadOnlyValueProps = Omit<ComponentProps<"span">, "className" | "style">;

/**
 * A value the role may not change, as words in the mono face (a remote tab's command row, its permission mode): it
 * wraps at any point so a long command stays in its row. `data-part="read-only-value"` names it for a spec.
 */
export function ReadOnlyValue(span: ReadOnlyValueProps) {
  return <span data-part="read-only-value" {...span} className="font-mono text-sm break-words" />;
}
