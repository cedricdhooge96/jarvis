import { useId, useRef, useState } from "react";
import type { ItemId } from "../protocol/generated/ItemId";
import { useBriefClamp } from "../hooks/useBriefClamp";
import { Button } from "./ui/Button";

/**
 * The Item's description cut to three lines, with More on the right. More shows only once the text runs past the cut, and it opens the text for this
 * Item only: another Item's brief starts cut.
 */
export function Brief({ itemId, text }: { itemId: ItemId; text: string }) {
  const [openId, setOpenId] = useState<ItemId | null>(null);
  const isOpen = openId === itemId;
  const textId = useId();
  const textRef = useRef<HTMLParagraphElement>(null);
  const isCut = useBriefClamp(textRef, text, isOpen);
  return (
    <div className="flex flex-col [&>button]:self-end" data-open={isOpen ? "" : undefined}>
      <p ref={textRef} className={isOpen ? "" : "line-clamp-3"} id={textId}>
        {text}
      </p>
      <Button
        variant="link"
        data-action="toggle-brief"
        data-item={itemId}
        aria-expanded={isOpen}
        aria-controls={textId}
        hidden={!isOpen && !isCut}
        onClick={() => setOpenId(isOpen ? null : itemId)}
      >
        {isOpen ? "Less ▴" : "More ▾"}
      </Button>
    </div>
  );
}
