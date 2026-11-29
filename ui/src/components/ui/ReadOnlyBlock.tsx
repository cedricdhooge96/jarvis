import { useId, useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { Button } from "./Button";
import { LockIcon } from "./LineIcon";
import { recipe } from "./recipe";

/*
 * A block of text the viewer may read and not change (user-flow P4 Task 14, the pick S2-A): the engine's frame of a full
 * prompt, `frame` (a solid edge, muted mono words under a lock and a caption), or a text that is read only here, `text`
 * (a paired browser's full prompt: a dashed edge, the words in the text colour). A long block shows its first `lines`
 * as the screen draws them (a long paragraph is many lines on a phone) and a "more" button while it hides words, so it
 * never pushes what follows off the screen.
 */
const block = recipe({
  base: "flex min-w-0 flex-col gap-1.5 border px-3 py-2",
  variants: {
    look: {
      frame: "border-edge border-l-2 border-l-fg-muted bg-surface-field",
      text: "border-dashed border-edge bg-transparent",
    },
  },
  defaults: { look: "frame" },
});

const words = recipe({
  base: "m-0 font-mono text-sm whitespace-pre-wrap [overflow-wrap:anywhere]",
  variants: {
    look: { frame: "text-fg-muted", text: "text-fg" },
    fold: { open: "", one: "line-clamp-1", six: "line-clamp-6" },
  },
  defaults: { look: "frame", fold: "open" },
});

export type ReadOnlyBlockProps = Omit<ComponentProps<"div">, "className" | "style" | "children"> & {
  look?: "frame" | "text";
  /** The caption over the words, after the lock ("Engine frame · before your text · read only"); none for none. */
  caption?: string;
  /** The words, kept as they are. */
  text: string;
  /** The lines it shows folded, as drawn (1 or 6), with "more" while words are hidden; all by default. */
  lines?: 1 | 6;
};

/** Read-only words in a bordered block, folded to `lines` drawn lines with a "more" toggle. */
export function ReadOnlyBlock({ look = "frame", caption, text, lines, ...div }: ReadOnlyBlockProps) {
  const [open, setOpen] = useState(false);
  const [hides, setHides] = useState(false);
  const id = useId();
  const ref = useRef<HTMLParagraphElement>(null);
  const folded = lines !== undefined && !open;
  // Whether the fold hides words: measured on the drawn lines, again when the block's width changes.
  useLayoutEffect(() => {
    const element = ref.current;
    if (element === null || !folded) {
      return;
    }
    const measure = () => setHides(element.scrollHeight > element.clientHeight + 1);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [folded, text]);
  return (
    <div {...div} className={block({ look })}>
      {caption === undefined ? null : (
        <span data-part="block-caption" className="inline-flex items-center gap-1.5 font-mono text-xs tracking-widest text-fg-muted uppercase">
          <LockIcon />
          {caption}
        </span>
      )}
      <p ref={ref} id={id} data-part="block-text" className={words({ look, fold: folded ? (lines === 1 ? "one" : "six") : "open" })}>
        {text}
      </p>
      {lines !== undefined && (open || hides) ? (
        <Button variant="link" aria-expanded={open} aria-controls={id} data-action="more" onClick={() => setOpen(!open)}>
          {open ? "less" : "more"}
        </Button>
      ) : null}
    </div>
  );
}
