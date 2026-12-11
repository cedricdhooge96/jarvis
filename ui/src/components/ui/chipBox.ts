import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * The bordered chip box, one recipe for its two
 * primitives: the attachment chip (`FileChip`) and the start screen's mono chip (`MonoChip`).
 * The start screen's later `.chip` rule cascades over the attachment rule on every chip:
 * at least 44px tall on the field colour, 3px by 8px, mono 12px. `line` is the plain bordered
 * chip, both a picked file's waiting to be sent and a workflow fact's; `uploading` is a picked
 * file's on its way (an indeterminate bar sweeps its bottom edge, `.chip.uploading`); `attention` a
 * workflow fact to check (`.chip.gold`). The `owner-` looks are whose move a PR waits on, in the PR view's next-move
 * box (board 6.4, user-flow Task 19, Ruling 2-R28): the owner's word colour on the board's cyan-dim edge (cyan while
 * Jarvis, a reviewer or CI acts, red once Jarvis is stuck, gold for the user: board 0.1). `success`
 * is a done Item's word (board 6.2's `.chip.ok`, "Merged" in its history head). The `source-` looks are where a setup
 * row's value comes from (board 3.5's `.chip.ok`, `.chip.g`, `.chip.n`; user-flow P1): found in a file in the success
 * colour, a guess, a gap to fill and a value the user set in gold (board 3.11), the default and an optional empty row
 * muted; the `outcome-` looks are what an Item of a batch came to in its report (board 6.3, P3 Task 16): merged
 * green, skipped muted, blocked red, done without a PR green (issue #90);
 * capitals, as the board's chips. `size`:
 * `touch` is at least 44px tall; `inline` takes its line's height, for a chip among words that is no touch target, in a
 * box of its own; `text` is an inline box that sits in a line of running words, the run line's `SETUP?` (a `flex` box
 * would break the line).
 */
export const chipBox = recipe({
  base: "relative max-w-full items-center gap-1.5 border bg-surface-field px-2 py-0.75 font-mono text-xs",
  variants: {
    look: {
      line: "border-edge text-fg",
      // A neutral tag (a repository, a batch; parity U8): muted capitals, as the card heads' tags and boards 4.1 and 5.16.
      tag: "border-edge text-fg-muted uppercase tracking-wider",
      uploading:
        "border-accent-dim text-fg-muted after:absolute after:-inset-x-px after:-bottom-px after:h-0.5 after:animate-upload-sweep after:bg-[linear-gradient(90deg,transparent,var(--color-accent),transparent)] after:bg-size-[40%_100%] after:bg-no-repeat after:content-[''] motion-reduce:after:animate-none motion-reduce:after:bg-accent motion-reduce:after:opacity-60",
      attention: "border-attention text-attention",
      success: "border-success text-success",
      "owner-danger": "border-state-others-ring text-danger",
      "owner-progress": "border-state-others-ring text-progress",
      "owner-attention": "border-state-others-ring text-attention",
      "source-success": "border-success text-success uppercase tracking-wider",
      "source-attention": "border-attention text-attention uppercase tracking-wider",
      "source-muted": "border-edge text-fg-muted uppercase tracking-wider",
      // MY DEFAULT (user-flow P4): cyan, the layer for every repository (D9 U2 A kept cyan free for it).
      "source-accent": "border-accent text-accent uppercase tracking-wider",
      "outcome-merged": "border-success text-success uppercase tracking-wider",
      "outcome-skipped": "border-edge text-fg-muted uppercase tracking-wider",
      "outcome-blocked": "border-danger text-danger uppercase tracking-wider",
      // Someone else closed its issue: nobody's move, muted as a skip (Ruling R41).
      "outcome-closed": "border-edge text-fg-muted uppercase tracking-wider",
      // Done without a PR (issue #90): a result that is not code, done as a merge is, so green.
      "outcome-noPr": "border-success text-success uppercase tracking-wider",
      // A review round's outcomes (the Review desk): the user's part is done. Approved and taken over go on as a merge
      // does, so green; a change request and a comment wait on the author, nobody's move here, so muted.
      "outcome-approved": "border-success text-success uppercase tracking-wider",
      "outcome-changesAsked": "border-edge text-fg-muted uppercase tracking-wider",
      "outcome-commented": "border-edge text-fg-muted uppercase tracking-wider",
      "outcome-takenOver": "border-success text-success uppercase tracking-wider",
      // Board 3.6's decides chip (user-flow P4, board 0.1: colour says who acts): `Auto` neutral, `You` gold; staged, gold
      // on the attention tint (it waits for Apply).
      "decides-auto": "border-edge text-fg-muted uppercase tracking-wider",
      "decides-you": "border-attention text-attention uppercase tracking-wider",
      "decides-staged": "border-attention bg-attention-tint text-attention uppercase tracking-wider",
      // Board 3.6's `This repo` badge: a value that is not the default, in cyan.
      here: "border-accent text-accent uppercase tracking-wider",
      // Board 3.6's `Yours` chip of an own step: violet, the plan's family.
      own: "border-state-plan text-state-plan uppercase tracking-wider",
      // Board 3.7's verdict chips (user-flow P4 Task 15; board 0.1: colour says who acts): `.chip` Will run cyan on the
      // edge, `.chip.g` Will ask you gold, `.chip.n` Skipped muted; Depends (D22, a fact not read yet) muted on a dashed edge.
      "verdict-runs": "border-edge text-accent uppercase tracking-wider",
      "verdict-asks": "border-attention text-attention uppercase tracking-wider",
      "verdict-skipped": "border-edge text-fg-muted uppercase tracking-wider",
      "verdict-depends": "border-dashed border-edge text-fg-muted uppercase tracking-wider",
    },
    // `control`: a chip that is a button (the decides chip that changes in place): a 44px touch target below the wide
    // breakpoint, its line's height at it.
    size: { touch: "flex min-h-11", inline: "flex", text: "inline-flex", control: `flex min-h-11 min-w-11 cursor-pointer justify-center wide:min-h-0 wide:min-w-0 ${PRESSED.tint} ${FOCUS_RING}` },
  },
  defaults: { look: "line", size: "touch" },
});
