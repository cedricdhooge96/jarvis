import type { ComponentProps } from "react";
import { FIT_COLUMNS } from "./gridColumns";
import { recipe } from "./recipe";

/**
 * A Settings section's parts side by side as the width grows (issue #60, `FIT_COLUMNS`): one column on a phone and
 * at 1440, two from 2560 on, never more. Each part keeps its own height (`items-start`), so a long list never
 * stretches the part beside it. `blocks` (default): parts with a caption of their own (Limits' agents, usage, rules
 * and holds), 24px apart. `rows`: ruled rows (Changed's and Search's links), 24px between the columns and none between
 * the lines, whose own edges rule them off.
 */
const columns = recipe({
  base: `grid min-w-0 items-start ${FIT_COLUMNS}`,
  variants: { look: { blocks: "gap-6", rows: "gap-x-6 gap-y-0" } },
  defaults: { look: "blocks" },
});

export type ColumnsProps = Omit<ComponentProps<"div">, "className" | "style"> & { look?: "blocks" | "rows" };

/** Parts in columns that come as the width grows: one on a phone and at 1440, two on a wide window, never more. */
export function Columns({ look = "blocks", ...div }: ColumnsProps) {
  return <div {...div} className={columns({ look })} />;
}
