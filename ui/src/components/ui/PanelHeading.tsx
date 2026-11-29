import type { ComponentProps } from "react";

export type PanelHeadingProps = Omit<ComponentProps<"h4">, "className" | "style" | "children"> & {
  /** The small muted capitals before the name: "Step 9", "Full prompt". */
  lead: string;
  /** The name, in the display face: "Review". */
  name: string;
};

/** A panel's heading (board 3.6's step panel, the pick S2-A's full prompt): its lead in small muted capitals, then its name. */
export function PanelHeading({ lead, name, ...h4 }: PanelHeadingProps) {
  return (
    <h4 {...h4} className="font-display text-base tracking-wider">
      <span className="font-mono text-xs text-fg-muted uppercase">{lead}</span> {name}
    </h4>
  );
}
