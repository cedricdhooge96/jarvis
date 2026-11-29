import { recipe } from "./recipe";
import { FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";

/**
 * The borderless 44px icon controls of the attachments, one recipe: they share the inset focus
 * ring (`.clip:focus-visible`, `.chip-remove:focus-visible`) and differ
 * in shape and tone. `clip` is the paperclip (`FilePicker.Trigger`): 44 by 42 at least (44 by 44
 * on the phone, a touch target), cyan, its count in the mono face. `remove` is a chip's cross
 * (`FileChip.Remove`): 44 by 42 (44 by 44 on the phone), muted, red on hover. Pressed, each fills in
 * its tone (`pressed.ts`).
 */
export const bareIconControl = recipe({
  base: `flex-none cursor-pointer rounded-none border-0 bg-transparent ${FOCUS_RING_INSET}`,
  variants: {
    look: {
      clip: `flex min-h-[42px] min-w-11 max-wide:min-h-11 items-center justify-center gap-1 px-2.5 font-mono text-sm/[normal] text-accent hover:enabled:text-accent-hover ${PRESSED.accent} disabled:cursor-default disabled:text-fg-muted`,
      remove: `grid h-[42px] w-11 max-wide:h-11 place-items-center p-0 text-fg-muted hover:text-danger ${PRESSED.danger}`,
    },
  },
  defaults: { look: "clip" },
});
