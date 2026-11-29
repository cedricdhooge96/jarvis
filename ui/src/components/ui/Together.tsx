import type { ComponentProps } from "react";

/**
 * Words that wrap as one (a separator and the link after it, the setup card's "· open the flow builder"): a line breaks
 * before them or after them, never inside, so no separator is left at a line's end.
 */
export function Together(span: Omit<ComponentProps<"span">, "className" | "style">) {
  return <span data-part="together" {...span} className="whitespace-nowrap" />;
}
