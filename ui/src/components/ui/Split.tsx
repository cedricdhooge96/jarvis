import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/**
 * Two columns side by side at the wide breakpoint, one under the other below it (user-flow P4): `list`, board 3.6's step
 * list and the panel beside it (3 to 2); `rail`, the pick S2-A's page and its narrow rail (the rest and 18rem).
 */
const split = recipe({
  base: "flex min-w-0 flex-col gap-4 wide:grid wide:items-start",
  variants: { look: { list: "wide:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]", rail: "wide:grid-cols-[minmax(0,1fr)_minmax(0,18rem)]" } },
  defaults: { look: "list" },
});

export type SplitProps = Omit<ComponentProps<"div">, "className" | "style"> & { look?: "list" | "rail" };

/** Two columns on a desktop, stacked on a phone. */
export function Split({ look = "list", ...div }: SplitProps) {
  return <div {...div} className={split({ look })} />;
}
