# The UI primitives

The HUD's shared library of small components (`.claude/rules/ui-components.md`). A screen or
feature component composes these; it never writes its own `<button>`, `<input>`, `<dialog>`,
bordered panel or badge. A missing primitive is added here first, with its test and a line below.

## Rules

- **A touch target is 44 by 44 CSS px at least on the phone** (below `wide`, spec §5.5): a control
  smaller on a desktop (a 42px field or paperclip, a 28px badge or link button, an inline link)
  takes `max-wide:min-h-11` (and `max-wide:min-w-11` where it can be narrow) in its own recipe.
  `e2e/phone.spec.ts` and `e2e/settings.spec.ts` (Settings) check every visible control of every
  screen at 390 × 844 (`e2e/sweep.ts`).

- **Every pressable control has a pressed look** (`pressed.ts`): what it shows while a finger or the
  mouse holds it down. A phone shows no hover, a tap shows no focus ring, and Tailwind's preflight
  sets `-webkit-tap-highlight-color: transparent`, so without it a tap shows nothing. A new
  primitive composes one whole string of `PRESSED` (or `PRESSED_IN_GROUP` for a part inside the
  control): `accent`, `danger` or `success` fills an outlined or bare control with its tone,
  `filled` steps a filled one to `--color-pressed`, `attention` fills the attention button, and
  `tint` puts `--color-pressed-tint` under a row whose words keep their own colours, with an
  `accent-hover` edge: the tint is dark, so every word colour on it keeps 4.5:1, and the edge is
  what shows the press (a row with no border needs another sign, as the hex's ring). Never write
  `active:`: the `pressed:` variant (`index.css`) is `:active` on a live control only (not
  `disabled`, not `aria-disabled="true"`), as specific as the `hover:not-disabled:not-aria-disabled:`
  looks and sorted after them, so a mouse press shows over the hover. It is a colour, never a
  movement, so it needs no reduced-motion rule. The hex cells' is scoped CSS beside their hover
  rules: the tint, and the ring in `accent-hover`. Hover stays behind `(hover: hover)` (Tailwind's `hover:` and `group-hover:` are; a scoped
  or arbitrary `:hover` rule must say so itself), so a tapped control keeps no hover look; a state
  that stays (selected, checked, open) has a look of its own, never a hover or focus one.
  `pressed.test.tsx` presses each one through the browser.

- **One recipe per primitive.** `recipe({ base, variants, defaults })` (`recipe.ts`) returns
  `base` plus one complete static class string per variant axis. Nothing is concatenated from
  fragments and nothing is merged, so Tailwind finds every class whole in this folder. The shared
  pieces are whole too (Ruling F2): the focus ring, `FOCUS_RING` and `FOCUS_RING_INSET` in
  `focusRing.ts`, which a recipe composes as a complete string, and the screens a part shows on,
  `WIDE_ONLY` and `NARROW_ONLY` in `shown.ts`, and the reactor columns a part of the PR view shows in,
  `WIDE_COLUMN_ONLY` and `NARROW_COLUMN_ONLY` there too (its slot's width against `--container-pr-view`, 440px, Ruling 2-R32). Recipes two primitives share live
  in their own file: `chipBox.ts` (the chip's box), `bareIconControl.ts`, `textLine.ts` (a 14px
  note or error line in its tone), `segment.ts` (a joined option's checked and unchecked looks: `FilterBar`'s and `Segmented`'s `joined`), `draftBox.ts` (the boards' `.draft` box: `Card.Draft`'s and `LineList`'s), `questionFrame.ts` (a Question's frame and head ink per kind, `QUESTION_FRAME` and
  `QUESTION_INK`, `Card`'s and a closed Question's `ListRow`'s; `QUESTION_RULE`, the rule inside a card, the Plan card's violet edge; `QUESTION_GLOW`, the glow of a Question that takes an answer, `Card`'s and `NeedsYouList`'s chip).
- **Colours are semantic tokens** (Task 19, the Tokens section of `.claude/rules/ui-components.md`).
  A recipe reads what a colour means (`text-fg-muted`, `border-edge`, `bg-surface-panel`,
  `text-state-question`, `text-danger`), never the palette (`text-gold`) and never a raw value; the
  palette and its meanings live in `src/index.css` `@theme`. A tone the model gives (`Tone` in
  `model/types.ts`: `start`, `question`, `permission`, `plan`, `qa`, `merge`, `blocked`, `merged`, `working`, `idle`,
  `success`, `danger`, `progress`, `attention`, `inactive`) becomes classes through one map,
  `tones.ts` (`TONES`: its `text`, `chip`, `word` and `stroke` per tone); `Ink`, `OwnerChip`,
  `StateChip`, the hex `Pressable` and `GateRing` build their tone axis from it (`toneVariants`).
  Variant names say meanings too: `Banner` `danger|attention|progress|held`, `Button` `attention`.
- **Sizes use Tailwind's scales** (`text-sm`, `tracking-widest`, the spacing scale) where today's
  value is on them, with no size tokens of our own (Ruling 19h). `text-sm` and its siblings also set
  a line-height, so a size is paired with the leading the element had: `/[normal]` on a button
  (the base `button` rule), `/[inherit]` where it inherited, plain where the string sets its own
  `leading-*`. Every size is on the scales since item 13 (mapping Down, Ruling I-12): an off-scale
  value took the step below a tie and the named size's own leading; `scripts/check-sizes.mjs` fails
  on a new arbitrary text, tracking, leading or spacing utility (geometry and the keywords allowed).
- **Placement is an axis, never a look.** A primitive that a parent places by name takes a closed
  `place` axis, none by default (`IconButton.Group`, `Banner`); a grid cell is never baked
  into a primitive's base.
- **Callers pass no classes.** No primitive takes `className`. `style` is accepted only where a
  primitive is placed by custom properties, typed `CustomProperties` (`--x`, `--y`).
- **Variants are closed sets**, never combinable booleans; a mode is its own variant component.
  State props (`selected`, `checked`, `expanded`, …) are state, not style flags.
- **React 19:** the ref comes through the `ref` prop (no `forwardRef`); compound parts read
  their context with `use()`. `aria-*`, `data-*` and the element's native props pass through.
- **Accessibility lives here:** focus rings, required names on icon-only controls, label and
  error links. Every icon-only control shows its name as a tooltip (`useTooltip`, spec item 11):
  `IconButton` (Settings, sound, notifications, `Dialog.Back`), the paperclip, a chip's Remove,
  `FoldToggle`'s +/− box, `Stepper`'s − and + and an
  `ImageViewer` thumbnail ("View <name>": a picture, no words). `HeadToggle` shows its words, so it
  takes none. A tooltip only repeats the name, so it is never the only home of a fact.
- `npm run check` enforces it: ESLint forbids raw `button`, `dialog`, `input`, `textarea` and
  `select` and non-custom `style` properties outside this folder (tests and `test-support.tsx`
  excepted), and `scripts/check-classes.mjs` fails a three-class string repeated across two
  component files. The token guard (Task 19, `scripts/token-guard.mjs`) reads the palette from
  `index.css` (every `--color-*` whose value is not a `var(`), so a new primitive is guarded with
  no second edit. It fails a palette utility (`text-gold`, `!bg-cyan-tint`, `drop-shadow-red`), a
  primitive custom property (`var(--color-gold)`, `bg-(--color-gold)`) or an arbitrary colour
  (`[#…]`, a colour function, a named colour inside `[…]`) in any string of `src/` outside
  `index.css`. In `src/model/`, a type-aware rule fails a colour name where it would become an
  answer (a return, a fallback, a value table, a tone-named type or property), unless its declared
  type already holds the word, as `GateWord` holds "red" (`scripts/guard.test.mjs`).

## Tokens

The state system's tokens (`src/index.css` `@theme`; `src/tokens.test.ts` pins each against board 0.1).
Primitives are the palette; the semantic names below are what a component reads.

- **State colours:** `state-start`, `state-question`, `state-review` (with `-edge` too: the Review card and REVIEW?), `state-permission` (gold, with `-tint`),
  `state-plan` (violet), `state-qa` (orange), `state-merge` (green, with `-tint` and `-edge`),
  `state-merged` (green-soft; its ring is `state-merged-ring`), `state-blocked` (red),
  `state-working` and `state-pr` (cyan), `state-others-ring` (cyan-dim), `state-orbit` (the working
  glint), `state-held` (slate), `state-down` and `state-down-ring` (a down machine), `state-idle`
  (muted), and `gate-off` (an unread gate arc). Every word colour keeps 4.5:1 on the field, on the
  cell and, for the first eight, on its own tint.
- **Motion:** `animate-state-ring` and `-glow` (2.4 s; `-fast` is 1.2 s), `-orbit` (6 s),
  `-crawl` (1.5 s), `-fade` (3 s), `-flash` (600 ms, once), `-sweep` (800 ms, once), and
  `animate-card-glow` (a card's box-shadow in `--card-glow`; `-fast` 1.2 s). A class that uses one
  adds its `prefers-reduced-motion` rule beside its own rules.

## Primitives

| Primitive | Variants | Added |
| --- | --- | --- |
| `HexCell` | `kind`: `item` (default; `state`, the model's `CellState`, gives one class of the closed set `cell-<slug>` and `data-word`, `data-sub`, `data-group`; `selected` (R13, issue #34: the hover's lift, on a phone too, and a 3px line on a keyline outside the ring), `arriving` (BLOCKED's flash, MERGED's sweep, once), `flipping` (HELD · PAUSED's hatch is its state's, P3 D6: the `paused` prop is gone), `fold` (`none`, `todo-fold`, `merged-fold`: an open phone fold's own cell, never the cells it shows), `ground` (`none`, `territory`: on an umbrella's ground, drawn at 0.92 in its tile so the ground shows round it, issue #45), `size` (`full`, default; `peek`: a 52 by 46 cell in a row, not at a slot, its number only: board 7.6's folded hive, P3 Task 12)), `request` (`rejected`: BLOCKED's look, else TODO's; `selected`), `epic` (issue #63, board P5-Flower: an epic at the heart of its children, `.cell-epic`, on their ground at 0.92, the territory's ground for its fill, its edge as its 2px ring and an inner ring at 80% of the tile, never moving; `selected`), `add`; `shown`; `style` by custom properties. Its `.cell-frame` draws the state's glow, ring, orbit, hatch and flash over the hex, a selected cell's line, and the outline. Parts: `HexCell.Word` (`struck`), `HexCell.Title` (an epic's title, cut after two lines, `data-part="title"`), `HexCell.Sub` (`tone`: `muted`, the whole sub-word on a desktop, one size smaller than the word on a phone with a long one in its short form, NO FREE MACHINE as NO MACHINE, D3 and R21 (`phoneSub`), `data-part="sub"`; `ink`, a lone "?" in the state's ink on a phone too; no cell passes it today, 2-R31), `HexCell.Badge` (CP), `HexCell.Check` (MERGED), `HexCell.Mark` (the batch mark under the number, D4: `E40`, `LOOSE`, muted, desktop only, `data-part="mark"`), `HexCell.Face` (a face that is no control, `span.hx` with `role="img"` and its required `aria-label`: a held Item's small cell in Limits and usage, board 5.16, P3 Task 17) | Simplify plan Task 3; the state system, user-flow MVP Task 15 |
| `Territory` | none; an umbrella's territory in the hive (issue #45; since issue #63 the "Flower", board P5-Flower, its epic a `HexCell` of kind `epic`), parts that never move (no loop, no transition): `Territory.Ground` (`ground`, `phoneGround`: the slots of the epic's and its children's tiles on a desktop and a phone; a hex per tile in `--color-territory-ground`, 1.04 times its tile so neighbours merge, no edge, `data-part="ground-wide"`, `"ground-narrow"`; under the cells, no pointer), `Territory.Counts` (`name`, `counts`, the model's `TerritoryCount`s, each a word, a coloured one after its dot; `label`, `onOpen`: the line under the hive, a button named "Open <label>", 44px on a phone) | Issue #45, #63 |
| `Pressable` | `variant`: `hex`; `selected` | Task 2; the option row moved to `OptionRow` (Task 8); the scope card went with the start screen, New batch's cards are `ChoiceCards` (P3 Task 14) |
| `Button` | `variant`: `primary` (with `aria-pressed="true"` it holds the pressed highlight: the DESIGN card's Approved, P4 Task 17), `secondary` (default), `ghost`, `link`, `attention`, `attention-primary` and `attention-secondary` (`.btn.gold.pri` and `.btn.gold`: the setup card's Looks right, filled gold, and its Add a test setup as an Item, outlined gold; user-flow P1 Task 12), `quiet` (board 4.2's "Continue without an issue": muted, underlined body words at the row's start, no box; P3 Task 13), `dim` (`.btn.dim`, the MERGE? card's Wait: edged in the line colour, muted words; locked, they fade; user-flow Task 17), `qa` (`.btn.ora`, board R.6's Run QA: outlined in the QA orange, filled orange when pressed; the Review desk Task 19b), `plan` (`.btn.vio`, the Plan card's Change…: outlined violet, filled violet when pressed; user-flow P2 Task 11), `danger` (the `place` axis went with the start screen and the Report, P3 Task 11); `outlinedLook()`, the `secondary` look for a link beside buttons (Settings Task 11) | Task 2 |
| `IconButton` | none; `aria-label` required (its tooltip shows it), `icon`; `IconButton.Group` (`place`: `settings`, the HUD grid's `settings` cell: sound, notifications and Settings, 3c Task 8; the cell was the button's before) | Task 2 |
| `Tooltip` | none; `useTooltip(text, own)`: the trigger's handlers and `aria-describedby` (merged with the caller's `own`; the tip tied only when it says more than `own["aria-label"]`), and the tip to render beside it; `placeBeside`, `lastInputWasKeyboard` and `supportsPopover`, which `Help`'s popover shares (issue #61) | 3c Task 8 |
| `Label` | `as`: `span` (default), `p`, `label`; `tone`: `muted` (default), `accent` (cyan, board 5.10's `.lbl.cy`: a pane of what the user granted, user-flow P2 Task 12), `success` (green, board 4.3's `.lbl.gr` Understood, P3 Task 14), `attention` (gold, board R.3's `.lbl.go` "Needs you (20)" over the desk's cards, the Review desk Task 14), `plain` (the text colour: board 6.3's Batches caption, P3 Task 16); `size`: `scaled` (default, 14px on a phone), `small` (12px there too: a head that holds one line, board 7.6, P3 Task 12) | Task 2 |
| `TextField` | `labelLook`: `caption` (default), `hidden`; `look`: `answer` (default), `line` (Task 12), `command` (the own frame in the mono face: the permission card's Always field, P2 Task 12), `code` (a one-time code typed in: the line, large and letter-spaced, final review), `number` (a small whole number, five figures wide, mono and centred: board 5.16's thresholds, P3 Task 17); `labelPart`; `error`; `typing` (`typing.ts`, issue #11: `verbatim`, the default of every look but `answer`, sets `spellCheck={false}`, `autoCorrect`, `autoCapitalize` and `autoComplete` `off` before the caller's own attributes, so a Mac neither turns `--` into a long dash nor corrects a folder; `prose`, `answer`'s default, keeps the browser's help; an `answer` field of a machine's words (an SSH alias, a clone folder) sets `verbatim`); `TextField.Adornment`; `TextField.Unit` (the unit after a `number` field, "%" or "Items": board 5.16's rule rows, P3 UI follow-up); `box` (Task 10) | Task 2 |
| `EntryList` | none; `EntryList.Item` (`text`, in the mono face and wrapping anywhere, and the chip or button at the row's end as `children`; `sign`: `add` leads the row with the accent's `+`, unread (board 3.1's ssh config aliases, user-flow P5 Task 7); an edge rule above each row but the first): board 5.10's "Always allowed in …" rows (user-flow P2 Task 12); `EntryList.Framed` (`number`, `text`, wrapping, never cut, in the `face` `text` (default) or `code` (a command, mono: Ruling R50 of P4), an optional `note` under it, and one chip and one action at the right as `children`; framed rows that join): board 3.6's reviewers of step 9 (Ruling R44 of P4) | P2 Task 12 |
| `Badge` | none; `link`, `open` | Task 2 |
| `Pane` | `Pane.Head` (`label`, `aside`: board 3.7's `.top`, two accent mono labels at the line's ends) and `Pane.Title` (the panel's bold `h3`; both user-flow P4 Task 15 fix round 1); `Pane.Selected` (board 3.6's panel of the entry chosen beside a list, the accent's edge on the panel's ground: the flow builder's step panel, user-flow P4 Task 13); `as`: `section` (default, named), `div`, `pre` (log lines, Task 4), `form` (Task 12); `Pane.Label`, `Pane.Status` (`tone`: `danger`, `muted`), `Pane.Actions` (Task 7; `look`: `ruled` (default, under a rule at the line's start), `step` (at the line's end, no rule: a setup screen's Re-check, Skip and Continue, user-flow P5 parity N3)), `Pane.Note` (`tone`: `plain`, `attention`, `danger`, `muted`, `success` (Settings Task 7: a host test's step that passed); Task 12: a 14px prose line, where `Pane.Status` is the mono state word plus its reason; `size`: `normal` (default), `small` (12px, 14px on a phone: board 0.1's `.ev` under a title, the line of a row of "What holds work now", bounded resources)), `Pane.List` (`columns`: `one`, `two`: side by side at the wide breakpoint, Settings Task 7; `fit`: two side by side on a wide window and never more, one at 1440 and on a phone, `FIT_COLUMNS`, Settings' machine cards, issue #60) and `Pane.Row` (1b Task 13: a Settings section's rows, Ruling C25), `Pane.Log` (a log's lines, the keyboard scrolls it; a grid whose four columns every line shares through a subgrid, so the time column is as wide as the widest time, issue #135); `Pane.LogLine` (`time`, `mark` and `word` as `Mark`'s, `after`: board 6.2's history row, a 1px edge rule above, the time a mono label in the first column, 44px at least, wider for "Wed 23:42" or a date, the mark, the words in the body face at `text-xs`, 10px gaps; user-flow Task 18) | Task 2 |
| `Banner` | `tone`: `danger`, `attention`, `progress`, `held` (the paused banner, P3 D6), `news` (board 7.1's next-day strip: a cyan edge on the panel, P3 Task 16); `icon` (an icon before the words in a row, 10px apart: boards R.6 and R.8's warning triangle, the Review desk Task 19b fix round 1); `as`: `p` (default), `div`; `place`: `hud` (the HUD grid's one `banner` slot; both HUD banners take it); `role`; `Banner.Bar` (`lead`: a `div` banner's head line on every width, its caption taking the room left and its buttons together at the end, never stacked: board 7.1's next-day strip, P3 Task 16); `Banner.Row` (a `div` banner's line and buttons, wrapping; Remote B Task 6) | Task 2 |
| `Wordmark` | none | Task 2 |
| `OwnerChip` | `tone`: each `Tone` (`TONES`); `motion`: `still` (default), `pulse` (an Item whose Worker is starting, still with reduced motion); the Item panel's state chip (the PR view's next move is `MonoChip.Owner` since user-flow Task 19) | Task 6 |
| `Ink` | `tone`: each `Tone` (`TONES`); `face`: `body` (default), `mono` (a path in running text, board 3.4's `~/Repositories`, user-flow P5, P5-R36) | Task 6 |
| `PickList` | `look`: `list` (default), `grid` (two entries to a row, each a 44px box with its words muted: the Review group's "+ Add reviewer", P3 D2, L3 B); `trigger` (the words of the button that opens it), `action`, `part`; `PickList.Item` (`onPick`, `data-*`, `tone`: `plain` (default) or `danger`, an entry that removes something: a user flow's Delete flow, P4 Task 14): one compact list of entries (36px rows, 44px on a phone) that closes after a pick, on Escape (which the dialog around it does not take) and on a press outside; the first entry takes the focus (the Review group's "+ Add reviewer", D13 U3 B) | P2 parity wave 2 |
| `PathText` | none; `children`: the folder as a string (the model's `homeShort`, "~/…"). Mono; each name with its "/" is one inline box, so a line breaks after a slash only (never "workt/rees", nor at a hyphen), and a name wider than the line wraps inside its box (board 5.10's "In" row) | user-flow parity fix 6 |
| `TypeBadge` | none | Task 7 |
| `FoldToggle` | none; `expanded`, `label` (its name), `controls`; `FoldToggle.Link` (its words alone in the board's mono link look, no box: the clean-up card's "Show the files", whose words the caller changes; user-flow Task 18); `FoldToggle.Chip` (its words in a cyan chip at its line's end, ▾ folded and ▴ open beside them, tinted while open, 44px tall on a phone: the PR view's "2 fix rounds", Decision D9 U1 B); `word` on the box: a mono capital word after it, the label still its name (board 3.9's "Details", user-flow P5 parity M6) | Task 7 |
| `Help` | none; `about`, `words`: a ? named "Help: <about>" whose words show at once in a popover anchored to it (issue #61: a hover after `HELP_HOVER_MS`, 150ms, with a bridge onto the words; a key's focus; a press keeps them, a second closes them; Escape, a press outside and the focus leaving close them), tied by `aria-describedby`, `aria-expanded` while shown, `data-action="toggle-help"`, the words `data-part="help"`; nothing without words; `HELP_LINE`, the line its ? ends. `SettingRow`'s and `Dialog.Section`'s `help`, the step panel's heading and `OptionRow.Why` use it; `words` a string or a few lines of phrasing content (they sit in a `span`) | issues #6, #61 |
| `ListRow` | `folding`; `expanded`; `kind`: `plain`, or a closed Question's card kind, the model's `AskKind` (its card's frame, `QUESTION_FRAME`, its heading and mark in the kind's ink, `QUESTION_INK`, no tint, no glow); `ListRow.Head`, `.Detail` | Task 7 |
| `NeedsYouList` | none; `count` (the caption "Needs you (n)", in the question's gold); `NeedsYouList.Row` (`kind`, the model's `AskKind`: its word, `ASK_WORDS`, in a chip of its kind's frame and ink that glows, `QUESTION_GLOW`; `title`, on one line, cut with an ellipsis: the row's press opens the card that holds it; 44px high): a phone's list of the open cards, board 7.6 | user-flow P6 Task 13 |
| `StateChip` | `tone`: each `Tone` (`TONES`) | Task 7 |
| `TextLink` | `look`: `text` (default), `label` (mono capitals, no underline: the MERGE? card's links, board 6.1, user-flow Task 17), `inline` (a link inside a list line: its phone 44px box takes its extra height back with negative block margins, so the line keeps its height; the DESIGN card's made part, P4 Task 17), `button` (an outlined button's look: a link that is a section's action, board 7.4's GET TAILSCALE, P6 Task 11); `open`; `TextLink.Download` (`href`, `name`: saves a file, no opener; Touch states; Settings Task 8: its `aria-label` and `data-*` on the link; `look`: `link` (default), `button`, the image viewer's Save, 3c) | Task 7 |
| `Card` | `kind`: the model's `AskKind`, `start`, `question`, `permission`, `plan`, `report` (cyan, board 5.6), `design` (the plan's violet, board 5.7; both user-flow P4 Task 17), `qa`, `merge`, `setup` (user-flow P1 Task 12: the setup card, gold), `review` (the Review card, board R.5: gold, `state-review`; the Review desk Task 12) (the card's `ask`; board 0.2 c: its frame `QUESTION_FRAME`, 1px all round, a permission's dashed, over its kind's tint, its head's label and time in its ink); `entering` (`card-enter` once); `waits` (the Question takes an answer: it glows, `card-glow` in `--card-glow`, a permission's 1.2 s; none under reduced motion); `Card.Head`, `.Status` (1b Task 13: `status`: `waiting`), `.Title`, `.DraftList` (`lines`: drafted lines in the draft box, one bullet each, board 4.2's Done when, P3 Task 13), `.Draft` (`face`: `body` (default), `mono`, the clean-up card's file box; `id` and `hidden` for a toggle that names it; user-flow Task 18), `.Options`, `.Evidence` (`align`: `start` (default), `end`: board R.5's skip line), `.AnswerForm`, `.Note` (`tone`: `plain` (default), `attention`, user-flow Task 17), `.Reason` (a failed step's reason under the title, red mono: board 5.14's FAILS line, the failure card of P4 D11), `.Size` (the MERGE? card's muted mono size line; `look`: `line` (default), `spaced`, its parts 10px apart with no separator: board R.5's risk and proposal), `.Links` (its row of links; both user-flow Task 17), `.Decision`, `.Command`, `.Answers` (`look`: `pair` (default), two abreast, `row`, in one row, each as wide as its label and never wrapped (board R.6's draft answers, Task 19b fix rounds 1 and 2), `stack`, one under the other: board R.5's Review card answers, the phone's under More answers; the Review desk Task 12), `.Spread` (two controls at a row's ends: board R.5's Skip for now and Skip), `.Actions` (no `.Terminal` nor `.Copyable` since parity fix 5: no card sends the user to a terminal, board 5.10); `.Title`'s `aside` (a control at the line's end: the Plan card's "− Detail", board 5.3); the Plan card's parts (user-flow P2 Task 11, boards 5.2, 5.3, 5.9): `.Field` (`label` in the kind's ink over its words) with `.List` (bullets) or `.MonoLines` (`lines`: mono lines of evidence, unboxed, board 5.6; `size`: `regular` (default), `small` (12px: board R.7's rows a Confirm approves, each on one line at 1440, the Review desk Task 16)), `.Strip` (`look`: `doubt`, a reviewer doubt, solid gold on the gold tint with its words in `--color-attention-soft`; `missing`, no review came, a dashed gold edge on the dark fill, P3 D1; `label`), `.Foot` (a rule in `QUESTION_RULE`, its words and a fold at the line's end) with `.Fold` (`expanded`, `controls`, `onToggle`: its words in the kind's ink, 44px on a phone), `.Section` (`label`, `id`: a labelled block under the rule), `.Ruled` (the same rule with no label: board 5.7's ways on after Approve; `look`: `above` (default), `around`, ruled under too: board R.7's rows a Confirm approves, the Review desk Task 16) with `.Pairs` (`lines`: a mono term and its words, the words under their term on a phone) `.DraftBox` (the draft box holding a line and the field under it: board R.6's fork card, its fork line over the Summary field; Task 19b fix round 2), `.Thread` (`place`, `mark`, `actions`: board R.6's deep review thread in the draft box, its place in cyan mono, its mark and controls on one row, its words under them; the Review desk Task 19b) (`titleId`: its `Card.Title`'s id, when a `Dialog` that holds it is named by it too, P3 Task 15) | Task 8 |
| `OptionRow` | none; `letter`, `recommended`, `chosen`; `OptionRow.Static`; `OptionRow.Group` (`initial`, named by `aria-label`) and `OptionRow.Radio` (`index`, `recommended`, `chosen`), a choice's radio group (3c fix round); `OptionRow.Approach` (`name`, `note`), an approach's name over its note inside a row (board 5.7); `OptionRow.Why` (`why`, `evidence`): the recommended row with a ? at its line's end (`Help`, "Help: the recommendation") whose popover shows the reason over its evidence (issues #25, #61) | Task 8; Approach user-flow P4 Task 17; Why issue #25 |
| `TextArea` | `look`: `note` (default), `field` (Task 9), `lines` (links or references one per line in the mono face, board 4.1, P3 Task 13), `code` (rater plan Task 12: prompt text the user owns; its Skills editor went in user-flow P4), `page` (`code` with no grip: the full-prompt editor and Import's file field, which take the height left and scroll by themselves, parity M3 of P4); only `note` and `code` show a resize grip (parity M4, P3: no board draws one); `labelLook`: `caption` (default), `hidden` (rater plan Task 12: a `SettingRow` names it); `error`; `typing` (as `TextField`'s, issue #11: `verbatim` the default of every look but `note`; a prose `field`, the draft's What and Done when, a plan's or a design's Change, Describe the work, sets `prose`); `TextArea.Adornment` (Task 9); `box` (Task 10) | Task 8 |
| `QaTest` | none; `QaTest.Shut` (`by`: "By hand" on a test a person runs, issue #139; `kept`: where a kept pass was given, issue #95), `.Open`, `.Why` (why a later round asks the test, issue #95), `.Verdicts`, `.Verdict`, `.Result`, `.Automated`, `.Run` (`state` `running`, `done`, `failed`), `.Ready` (`state` `checking`, `restarting`, `ready`, `notReady`, `sessionExpired`) | Task 8; issues #67, #95, #84, #139 |
| `CheckRows` | `ground`: `merge` (the rules in `--color-state-merge-edge`), `panel` (in `--color-edge`); `rows`, the model's `CheckRow`s: a mark (`ok` ✓ success, `warn` ! attention, `run` ◌ progress, `wait` … and `off` – muted, `bad` ✗ danger, each with a hidden word), the label in mono capitals at one width, the value (a `warn` row's in attention, a `bad` row's in danger); `layout`: `inline` (default: the label beside its value), `fit` (the PR view's: in a desktop container narrower than `--container-pr-view` (440px) the label, 12px, above its value, 14px, each row at least 34px, a value wrapping at its words; inline from 440px and on a phone; Ruling 2-R32, board pr1280-a) | user-flow Task 17 |
| `Mark` | `mark`: the model's `CheckMark` (`ok` ✓ success, `warn` ! attention, `run` ◌ progress, `wait` … and `off` – muted, `bad` ✗ danger) or null (an empty place of the same 16px width); `word`, read in the sign's place (none with no mark): a check row's and a history line's mark | user-flow Task 18 |
| `Dialog` | `size`: `regular` (default), `wide`, `sheet` (user-flow P4 Task 13: a bottom sheet over a page, the window's width at its foot, 85% of its height at most, scrolling inside itself under the accent's top edge: board 3.6's phone, a step's deep settings), `card` (one Question card held wide over the main area, the card its frame: board 4.4's start card, P3 Task 15), `page`, `viewer`; `labelledBy` (the id of a heading of its own inside that names it, a card's `Card.Title`: then no `Dialog.Title`, and `Dialog.Close` gives the ✕ at the line's end; P3 Task 15); `Dialog.Title` takes `tone` (`plain`, `accent`: cyan capitals, board 4.1) and `onClose` (a ✕ named Close at the title line's end); `Dialog.Actions` takes a `lead` (a control at the row's start, before the buttons; on a phone a row of its own above them: board 4.1's switch, P3 Task 13); `size`: `regular` (default), `wide` (3B Task 12: a table's columns, 640px), `page` (Settings Task 3; the user's look: the whole window on every width, no border, the rail layout at the wide breakpoint and one column below it, `Main`'s content the whole width beside the rail, up to ultra-wide, each paragraph at most `max-w-prose` (issue #60); it opens with its title focused, so no field raises a phone's keyboard over it; Settings' final review retired `sheet`, which nothing used), `viewer` (3c Task 5: `ImageViewer`'s, the whole window below the wide breakpoint and at it a panel of `min(1200px, 100vw - 48px)` by `min(760px, 100vh - 48px)`; it opens on its first control); `open`, `onClose` (its `CloseReason`, Settings' final review: `asked`, a request the page answered, or `forced`, a close it could not refuse, such as Android's second system Back), `onCancel` (Settings Task 3: `false` keeps it open on Escape), `returnFocus`; `Dialog.Form`, `.Body` (Task 17), `.Title` (required; `look`: `shown` (default), `hidden`, Settings Task 11), `.Note`, `.Error`, `.Status` (P3 Task 14: `tone` `read` (its `caption` in the success colour, its words plain: board 4.3's Understood line), `refused` (danger: its FAILS "Not a source"), `reading` (muted); a polite `status`, never an alert, one line tall while empty), `.Section` (1b Task 13; `look`: `caption` (default), `page` (Settings Task 11: a 22px heading, focusable by script (`tabIndex=-1`), `titleShown` `wide` or `always`, `lead`, `readOnly` `{tag, line}`)), `.Actions` (at the end of the row); a `page`'s `.Head`, `.Nav`, `.Main`, `.Foot` (Settings Task 3), `.Back` (Settings Task 4: `heading`, `headingRef`, Back's own attributes and press; Task 11: in `.Head`) | Task 9 |
| `Stepper` | `kind`: `field` (default), `readout` (Task 12); `labelLook`: `caption` (default), `row` (P3 Task 14: the caption at the line's start and the box at its end, over a rule, board 4.3's limits row), `beside` (user-flow P5, P5-R28: the box at the line's start, its caption after it, no rule: agents at once on a machine card), `hidden` (Settings Task 11: a `SettingRow` names it); `tone`: `live` (default), `staged` (Settings Task 11); `value`, `min`, `max`, `onChange`, `label`; `Stepper.Minus`, `.Value` (field), `.Output` (readout), `.Plus` | Task 9 |
| `FactList` | `look`: `boxed`, `rows`, `wrap` (Settings Task 8: a host card's facts side by side, each term over its value, wrapping), `panel` (Settings Task 10: About's facts, each term over its value in a bordered panel, as many 18rem columns as fit: three in 1440's Settings, more on an ultra-wide window, one on a phone, issue #60); `FactList.Item`'s `width`: `cell` (default), `row` (the whole row of a panel: About's data folder and log path, user-flow P5, P5-R30), `marked` (user-flow P1 Task 12: the setup card's rows, board 3.5: term, value and a mark at the line's end, the mark under the value below the wide breakpoint); the `dl`'s `data-*` pass through; `FactList.Item` (`kind`: `text`, `code`, `path`: breaks at its separators, Settings Task 11; `tone`: `plain`, `muted` (a value that is none), `attention` (one that needs the user); `mark`: the `marked` look's third cell, refused by the other looks); `FactList.Path` (a path on a line of its own inside a value: a tool's place) | Task 8 |
| `FilePicker` | none; `accept`, `multiple`, `onFiles`; `FilePicker.Trigger` (`aria-label` required) | Task 10 |
| `FileChip` | none; `kind`: `image`, `file`; `status`, `uploading`, `thumbnail` (3c Task 5: a picked picture's `ImageViewer` or `ImageViewer.Still` in place of the icon); `FileChip.List`, `FileChip.Remove` | Task 10 |
| `ImageViewer` | `size`: `tile` (72px, a sent attachment), `chip` (44px, a picked file's chip); `src`, `name`; `ImageViewer.Still` (an SVG's thumbnail alone, the same sizes) | 3c Task 5 |
| `LineIcon` | `tone`: `inherit` (default), `accent`; `size`: 16, 20, 22; `WarningIcon`, the 16px warning triangle (boards R.6 and R.8's gold banners); `LockIcon`, the 16px lock (a permission card's label, a read-only `Dialog.Section`); `BackIcon`, the 20px chevron (a page's Back); `CloseIcon`, the 20px cross (a dialog's ✕, P3 Task 13); `CogIcon`, the 16px cog (a batch chip's menu, `FilterBar`'s action, issue #35), drawn as the header's Settings cog; `SoundIcon` (`state`: `on` a speaker with waves, `off` crossed, `waiting` three dots, never the waves) and `BellIcon` (`state`: `on`, `off` struck through), 22px, the header's sound and notifications buttons (3c Task 8) | Task 10 |
| `HeadToggle` | `look`: `box` (default), `caption` (the words in the caption's capitals, cyan, no box: board 7.6's hive head "OPEN ▾", P3 Task 12); `expanded`, `controls`, `aria-label` required | Task 11 |
| `Switch` | `tone`: `live` (default), `staged` (Settings Task 11: gold); `width`: `fill` (default: the whole row on a phone), `fit` (its words' width beside the field it turns on, D17 U6 A); `checked`, `label`, `detail` (optional), `onCheckedChange`, `disabled` (greyed, its knob still on its value's side: rater plan Task 11); `Switch.Bare` (the track alone in a 44px hit box, `aria-label` required: board 4.4's Out column, P3 Task 15) | Task 12 |
| `Meter` | `look`: `inline` (default; board 5.13's usage card: the label, a 6px track and the number on one line, a gold fill), `stacked` (board 5.16's Limits and usage, P3 Task 17: the label and the number over an 8px track the full width, an accent fill); `label` (what it measures: "7 days"), `percent` (0 to 100, kept on the bar and rounded for its words; null: "unknown", an empty bar and no value); `role="meter"` with its value words, the track in the edge colour (the fill's width is the custom property `--meter`), the number in the text colour | user-flow P2 Task 15 |
| `MonoChip` | `tone`: `plain` (default), `attention`; `MonoChip.Blocks` (board R.6's orange Blocks on a deep review's draft thread whose finding blocks, the risk's colour; `MonoChip.Outcome` draws a review round's outcomes by who acts, R.0: approved and taken over green, changes asked cyan on the others' ring, commented muted; the Review desk Task 19b); `MonoChip.Here` (board 3.6's cyan `This repo` badge, `data-part="this-repo"`, user-flow P4 Task 13); `MonoChip.Own` (board 3.6's violet `Yours` chip of an own step); `MonoChip.Source` also takes `repo file` (REPO FILE, green, D18); `MonoChip.Tag` (a neutral tag, a repository or a batch: muted capitals at its line's height, parity U8: Add work's repository, a held Item's batch in Limits, the Item panel's chips); `MonoChip.State` (`tone`: `danger` red, `attention` gold, `success` green: a state in a list in board 0.1's capitals, a machine's GONE, NOT TICKED (user-flow P5 parity M4), Tailscale FOUND and a device PAIRED BY ITSELF or CONFIRMED BY YOU (board 7.4, P6 Task 11)); `MonoChip.Owner` (`tone`: `progress` (Jarvis, a reviewer or CI at work: cyan), `danger` (Jarvis stuck: red), `attention` (you: gold): the owner of a PR's next move by board 0.1, the word in that tone on the cyan-dim edge, Ruling 2-R28, parity pass 1, at its line's height; user-flow Task 19); `MonoChip.Done` (board 6.2's `.chip.ok`: a merged Item's "Merged" at its history head's right, edge and word in the success colour, at its line's height; parity fix 10); `MonoChip.Waits` (the gold `SETUP?` beside a repository's name in the run line, D4: the square box at its line's height, attention edge and word, capitals, `data-part="waits"`; user-flow P2 Task 15); `MonoChip.Source` (`source`: a `SetupChip`, where a setup row's value comes from, board 3.5's chips: found green, proposed, needs you and set here gold (board 3.11, Decision D9 U2 A), default and "set this or leave it" muted (D9 U4 B); capitals at its line's height, `data-part="source"` and `data-source`; user-flow P1 Task 12); `MonoChip.Fact` (the plain chip at its line's height, no touch target: board 4.4's fixed Feature flow chip, D11, P3 Task 15); `MonoChip.Outcome` (`outcome`: `merged` green, `skipped` muted, `blocked` red, `closed` muted, `noPr` green as NO PR (issue #90), in capitals at its line's height, `data-outcome`: an Item's row of a batch's report, board 6.3, P3 Task 16); `MonoChip.Word` (`look`: `review`, `merge`, `working`, `others`, `merged`, `idle`, `blocked`, the model's `DeskLook`; `word`, `sub`: board R.0's desk row words `.wd`, the cell's word and second word in the colour of who acts, REVIEW? and MERGE? on their tints, a second word on an `idle` word in the accent (TODO · READING), no motion; its own recipe, as the chip box's field ground would cover the tints; the Review desk Task 14) | Task 12 |
| `StepStrip` | `label` (the group's name); `StepStrip.Marks` (`marks`: each `number`, `name`, `mark` (the wire `Mark`: `done` a small solid dot, `current` a ring with the orbit, `yours` gold, `skipped` struck, `next` slate, `failed` red with a cross) and `label`, `step <n> <name> <state>`; each mark a `<button>` with `aria-pressed`: a press pins its number, name and state under the marks until another press, a press elsewhere, Escape or the focus leaving; its step's name and state as a tooltip too; one row of sixteen at the wide breakpoint, two rows of eight on a phone, each a 44 by 44 touch target, the row taking the panel's 12px side padding), `StepStrip.Legend` (`marks`: the sign and word of each) and `StepStrip.Box` (`mark`: `current`, `yours`, `failed` edge the box; `heading`, `facts`; `limit`: `within`, the default, or `above`, a red line "above the limit" under the facts, issue #107); board 5.14. The orbit is the only motion and `motion-reduce` stops it | user-flow P2 Task 14 |
| `MoveBox` | `look`: `boxed` (default; a 1px edge in `--color-state-others-ring`, 8px by 10px in), `bare` (no edge: a move with no owner); `place`: `none` (default), `pr-view` (across all columns of the PR view's grid, `col-span-full`); on a desktop and a phone alike; board 6.4's next-move box, a row of words with 10px gaps | user-flow Task 19 |
| `LineList` | `place`: `none` (default), `pr-view` (across all columns of the PR view's grid, `col-span-full`); `label` (its name, a `Label` over it that names the list), `lines`: board 6.4's fix rounds, the label over the boards' `.draft.mono` box (`draftBox.ts`, which `Card.Draft` shares), 4px apart, one line an `li` | user-flow P1 Task 13 |
| `PrList` | `lines` (each `pr`, `title`, `author`); `linePart` (each line's `data-part`): board R.1's PR lines, the PR in the muted mono face, the titles lined up in a shared column, the author muted | the Review desk Task 6b |
| `ConfirmDialog` | `tone`: `plain` (default), `danger` (Settings Task 11: yes destroys something); `open`, `title`, `detail` (what a yes does, a note under the question: P3 Task 16's Close the batch), `children` (a choice that goes with the yes, between the detail and the buttons: a `Switch`, Close the batch's "Drop their open Questions", issue #14), `confirmLabel`, `cancelLabel` ("Cancel" by default; Settings Task 5's "Keep editing"), `onConfirm`, `onCancel`, `returnFocus` | Task 17 |
| `StateWord` | `tone`: `plain`, `working` (WORKING, board 5.1), `attention`, `held` (PAUSED, P3 D6), `muted` | Final fix wave |
| `ReasonList` | none; `reasons`; nothing while empty | 1b Task 13 |
| `PickChips` | none; `label` (the open point: shown over the chips, the group's name), `options` (`text`, `tag`: "default" is part of an answer's name), `value`, `onValueChange`, `disabled` (a closed card shows its picks): a "You decide" point of the Plan card (board 5.2, Decision D5) as a radio group of small chips, the picked one violet on its fill with a tick, one tab stop, the arrows moving the pick, 44px tall on a phone | user-flow P2 Task 11 |
| `Stack` | `gap`: `none` (default), `tight`, `normal`, `loose` (0, 4, 8 and 12px); `inset`: `none` (default), `row` (a setting row's inset, for lines under a `SettingRow`: the Machines tab, user-flow P5 parity M8); `Cluster` (`look`: `packed` (default: a wrapping row of small parts, centred, 8px apart), `spaced`, `ruled` (packed under an edge rule: board 3.4's clone folder line, P5 Task 9; `Cluster.Name`, the name its line starts with, 7.5rem wide so the parts after it line up row under row: the Limits tab's builds and model calls per machine, bounded resources final review) (16px between a line's parts, its lines 8px: board 3.6's tools row, user-flow P4 Task 15)): the two layouts a Settings tab's editor, list and note share (user-flow P2 Task 13) | user-flow P2 Task 13 |
| `ReadOnlyValue` | none; a value the role may not change, as words in the mono face, breaking anywhere, `data-part="read-only-value"`: a remote tab's command row and permission mode | user-flow P2 Task 13 |
| `ReadOnlyBlock` | `look`: `frame` (default: the engine's frame of a full prompt, a solid edge, muted mono words under a lock and its `caption`), `text` (a text read only here: a dashed edge); `text`, `lines` (`1` or `6`: folded to its first lines as the screen draws them, `line-clamp`, with a "more" button while words are hidden, `data-action="more"`): the pick S2-A's read-only blocks | user-flow P4 Task 14 |
| `PanelHeading` | none; `lead` (small muted capitals: "Step 9", "Full prompt"), `name`: a panel's `h4` heading (board 3.6's step panel, the full-prompt page) | user-flow P4 Task 14 |
| `SizeLine` | none; `bytes`, `limit`: "1.3 KiB of 64 KiB" muted, over the limit "Too large: 65.1 KiB of 64 KiB" in the danger tone, `data-tone` (Your instructions, an own step's text, a full prompt) | user-flow P4 Task 14 |
| `Split` | `look`: `list` (default: board 3.6's step list and its panel, 3 to 2), `rail` (the pick S2-A's page and its 18rem rail): two columns at the wide breakpoint, stacked below it | user-flow P4 Task 14 |
| `Columns` | `look`: `blocks` (default: a section's parts with captions of their own, 24px apart), `rows` (ruled rows, Changed's and Search's links, none between the lines): a Settings section's parts side by side as the width grows (`FIT_COLUMNS` in `gridColumns.ts`, which `Pane.List` `fit` shares: 50rem at least each and never more than two, so one on a phone and at 1440, two at 2560 and 3440; the maintainer, 2026-12-02), each its own height | issue #60 |
| `AddField` | none; `label`, `placeholder`, `value`, `onValueChange`, `error`, `button`, `onAdd`, `note`, `action`, `field` (the field's `data-field`, P5 Task 9's `repo-link`): a command typed in with the button that adds it (Enter too), a mono field with its refusal and note under it: the Permissions tab's "+ Add", the Review group's typed command | user-flow P2 Task 13 |
| `ToggleChips` | none; `label` (shown beside the chips, the group's name), `options` (`value`, `label`), `values` (the ones that are on), `tone`: `live` (default), `staged` (gold, waits for Apply), `onToggle(value, on)`, `disabled`: a few values each on or off, a `group` of `button`s with `aria-pressed`, an on chip green with a tick, an off chip muted, 44px tall on a phone (the Review step's "Blocks on", board P2-D) | user-flow P2 Task 13 |
| `FilterBar` | none; `label` (the caption at its left, "Show"), `value`, `options` (each `tone`: `live`, `done`, the success colour, D9; an optional `short`, its words on a phone, its name staying the whole words; a phone shows no caption, board 5.1's phone), `onValueChange`: a radio group of joined options, the checked one filled (board 5.1's batch chips, `.seg`), 44px tall on a phone; its keys are `radioKeys.ts`'s `useRadioKeys`, which `Segmented` shares. An option may carry an `action` (`FilterAction`: `label`, required, its name and its tooltip; `icon`; `expanded`; `controls`; `onPress`): a plain button joined after the option in its tone, never a radio (Tab reaches it, the arrow keys pass it), its border and icon in the accent while what it opens is open, its focus ring the library's, 44px square on a phone (issue #35: the cog on a batch's chip) | P3 Task 12, issue #35 |
| `ChoiceCards` | none; `label` (the caption over the cards, the group's name), `value`, `options` (`value`, `title`, `detail`), `onValueChange`: a radio group of cards two abreast on every width (board 4.3's sources), each its accent mono title over 12px muted words, 8px by 10px in, the checked one on the accent edge and tint, one tab stop, the arrows moving the check (`useRadioKeys`), 44px tall on a phone | P3 Task 14 |
| `Segmented` | `labelLook`: `caption` (default), `hidden` (Settings Task 5: a `SettingRow` names it); `look`: `spaced` (default; the checked option shows a ✓ before its words, Ruling R42 of P4), `joined` (board 4.1's after-rating switch and the batch menu's New Items, parity M1: one control, the checked segment filled with a ✓; its states are `segment.ts`'s `SEGMENT`, which `FilterBar` shares); `tone`: `live` (default), `staged` (Settings Task 11); `label`, `value`, `options` (2 to 6, wrapping: rater plan Task 11's ladder steps; each may be `disabled`, which the arrow keys pass by, its reason the caller's words beside the group, and may say `who` acts: `you` checked in gold, `auto` neutral, board 3.6's Who decides, P4 Task 14), `onValueChange` | 3B Task 10 |
| `Select` | `labelLook`: `caption` (default), `hidden`; `width`: `fill` (default), `wide` (at least 12rem), `short` (at least 8rem) beside other parts of a wrapping row (user-flow P4 Task 13); `label`, `value`, `options`, `onValueChange`: one value out of a list that may be long, a native `select` in the field's frame with the boards' cyan `▾`, 44px tall, 16px on a phone (board 4.1's Repository) | P3 Task 13 |
| `ChipSelect` | none; `aria-label` required, `value`, `options`, `onValueChange`, `disabled`: a native `select` in the plain chip's box, `tone` `muted` (the model and machine chips: muted mono words) or `accent` (the flow chip: cyan words on the dim edge, board 4.4), and the cyan `▾` that says it can change; its line's height on a desktop, 44px and 16px on a phone (board 4.4's model and machine chips, D14; the flow chip of boards 4.1 and 4.4, user-flow P4) | P3 Task 15 |
| `TickList` | none; `label` (names the list), `items` (`value`, `label`, optional `done` `{link, href}`: a done row, no box, its words then its link), `values` (the ticked ones), `onToggle(value, ticked)`: rows to tick, each a drawn box (filled in the accent with its tick once ticked, its focus ring the box's) and its words, the native check box unseen over the whole row (its touch target), an edge rule above each, 36px tall, 44px on a phone (board 4.1's Pick issues) | P3 Task 13 |
| `TickCard` | `ticked` (the accent's edge; unticked: the edge colour and a muted name, no opacity: every word keeps 4.5:1); `TickCard.Head` (`label`: the box's name, `checked`, `onChange`, `disabled` (a read-only tick: a remote device's Settings, P5 Task 8), `name`, `facts`, `tick`: the words at the line's end, `chip`): one check box under the whole line, the drawn box of `tickBox.ts` (`TickList`'s too), 44px on a phone; the card's rows as children; `TickCard.Note` (board 3.1's `.ev`: a small muted line); `TickCard.Columns` of `TickCard.Column` (board 3.9: two columns under a 1px rule, a machine's steppers and its room line beside them, one under the other on a phone; bounded resources Task 14). Board 3.1's machine card; `frame`: `card` (default), `row` (a ruled row inside one pane with no box of its own: board 3.4's repositories, P5 Task 9); `.Head`'s `tick` words optional | user-flow P5 Task 7 |
| `TickChips` | none; `label` (names the list), `chips` (`value`, its `data-machine`; `label`; `ticked`; an optional muted `note`), `onToggle(value, ticked)`, `action` (each box's `data-action`), `end` (words at the line's end after the chips: board 3.4's order, fix round 1): ticks as chips on one wrapping line, each the drawn box of `tickBox.ts`, its name and its note, edged in the line colour, ticked in the accent's edge on its tint, `aria-checked` said, 44px on a phone (board 3.4's machines of a repository) | user-flow P5 Task 9 |
| `StepTrail` | none; `label` (names the list), `steps` (`id`, `label`), `current`: the steps' words in mono capitals, a dot between, the current one in the accent, underlined, `aria-current="step"`; words, no control (board 3.1's `1 Machines · 2 Repositories`) | user-flow P5 Task 7 |
| `ScreenHeading` | none: the `h1` of a screen of its own in the display face, 18px (16px on a phone; board 3.1's `.h1`) | user-flow P5 Task 7 |
| `WorkRow` | `mark`: `ok` (✓ success), `ask` (? attention), `bad` (✗ danger), each with its hidden word; `WorkRow.List` (`label`: the caption that names the rows), `.Name` (the number, bold), `.Text` (the words, taking the room left), `.Tag` (the repository: muted capitals, parity U8), `.Chip` (a plain chip at its line's height: the flow), `.Caption` ("flow"), `.Note` (muted: "proposed"): board 4.1's "Jarvis understood" rows, bordered on the panel's ground, wrapping on a phone | P3 Task 13 |
| `Tabs` | `flow`: `scroll` (default: one line scrolling inside itself), `wrap` (rows, nothing scrolls: a repository's pages, rater plan Task 12), `phoneScroll` (one scrolling line on a phone, rows from the wide breakpoint up: the flow tabs, Ruling R43 of P4); `look`: `box` (default, joined boxes), `line` (mono capitals on one edge rule, the selected tab in the accent over a 2px rule: board 4.1's Add work tabs, P3 Task 13); `label`, `value`, `options` (any number; each option's `data-*` on its tab; `later`: a tab not built yet, dim and disabled, which the arrows pass over, board P1-T-B's "Flows · later", user-flow P1 Task 14), `onValueChange` | Settings Task 3 |
| `ReloadButton` | none; `reload` (the browser's by default): a remote tab's one Reload, on the engine banner and the pair screen | Remote B Task 6 |
| `QrCode` | `value` (the text it holds: the engine's pair address, D5), `label` (its name: it shows no words); `uqr`'s matrix drawn as one SVG path of unit squares, dark modules on a light ground with a quiet zone of `QR_BORDER` modules, from the component tokens `--color-qr-module` and `--color-qr-ground`; no `innerHTML`; 140px (board 7.4) | P6 Task 11 |
| `OneTimeCode` | `size`: `pair` (default: a code to type on another device, the gateway's pairing code, large mono, 36px on the phone, 60px at the wide breakpoint), `row` (board 3.3's sign-in code on a tool row: 20px in the accent; user-flow P5 Task 8); wrapping between its groups, never past the edge | Remote B Task 8 |
| `ToolLine` | `tone`: `found` (✓, muted words), `needs` (gold !: the user acts), `running` (cyan, the mark breathes with `animate-state-fade`, still with reduced motion), `failed` (red ✗), `off` (muted –); `name` (bold), `state`, `actions` (the line's buttons); `ToolLine.List`; `ToolLine.Detail` (`face`: `mono`, `body`, `row`, `field` (a captioned field and its button, the button level with the field, parity N5): the boards' `.draft` box, indented to the name on a desktop), `.End` (a detail's buttons at its end), `.Command` (a command in the mono face), `.Grow` (a field that takes the rest). A phone puts the words and buttons under the name. Boards 3.3 and 3.9's tool row | user-flow P5 Task 8 |
| `ApplyBar` | `mode`: `staged`, `applied`, `undone` (Settings Task 11: an Undo's result, no Undo), `failed`; `heading`, `changes`, `notes` (Task 11, the caller's words), `busy`, `undoable` (Settings Task 5: no Undo when false), `onApply`, `onDiscard`, `onUndo`, `onDismiss` (the user's look: Dismiss; none by default) | Settings Task 3 |
| `SectionNav` | `look`: `rail`, `list`; `rows` (`SectionRow`s), `current`, `onOpen`, `search` (`value`, `onChange`), `changed` (`count`, muted at zero; `current`, `onOpen`); `SectionLink` (Settings Task 6: `row`, `onOpen`); a row's NEEDS YOU in its tone (`attention` gold, else red) | Settings Task 3 |
| `SettingRow` | `tone`: `default`, `set`, `staged`; `asideAt`: `end` (default), `head` (on the head's line before a control placed under it: the Machines tab's Tie, P5 Task 9), `name` (on a phone the aside right of the name, the control under: board 5.16's usage rules, D17 U6 A); `back`: `default` (Use default, `use-default`), `layer` (Reset, `reset`: back one layer, a Setup row, user-flow P1 Task 14); `label`, `mark`, `crumb`, `onUseDefault`; a control row (`children`, `place`: `end` (default), `under` (the row's width under the words), `fill` (the row on its card's columns, issue #5: the words' 12rem, the field, a line's action, the chip, Reset, all on one baseline; on a card under 48rem the words, then the control, then the chip and Reset); `aside` (a chip at the line's end); `landed`, `hint`: muted lines inside the row, Settings Task 11; `help` (issue #6: a ? after the label, its words in a popover, `Help`, issue #61); its mark in capitals) or a link row (`onOpen`; on the phone Use default right under it); `SettingRow.Grid` (a card: its `fill` rows share its five columns through `subgrid`, two a line from the container's 7xl (issue #60), so every field ends on one edge whatever a row's chip, Reset or Remove; any other part takes its width; a `fill` row alone is a card of its own), `SettingRow.Lines` and `SettingRow.Line` (`action`: a list's line in a `fill` row, its Remove in the card's action column on its field's baseline: a Setup row's checks) | Settings Task 3 |
| `HostCard` | `tone`: `plain`, `danger` (red edge and tint: a host that needs the user); `frame`: `card` (default, a list item of its own), `inset` (inside a machine card, board 3.9: a rule above it, no name of its own, red tint padded in danger; user-flow P5 Task 8); `expanded`, `onToggle`; `HostCard.Head` (`place`, `name`, `toggle`: the `FoldToggle`'s name and `data-*`, `actions`: `machine` and `buttons`, one group named "Actions of <machine>", a line of their own on a phone, issue #60), `.Kind`, `.State` (`tone`: a `HostTone`), `.Count` (Settings Task 11: a muted fact beside the state, kept whole), `.Reason`, `.Body`, `.Column` (`label`). `Pane.Row` has no head nor tone, and `ListRow`'s head is one button, so neither carries a card with buttons beside its toggle | Settings Task 7 |
| `CardHead` | none; `CardHead.Name`, `.Tag` (a small bordered mono word in capitals, no touch target's height), `.Mono` (muted mono words: a host's place), `.Actions` (at the line's end; `label` makes them a named group, `look` `end` (default) or `row`: a line of their own on a phone, each button sharing it, issue #60): a Settings card's head line, which `HostCard.Head` and the Remote HUD's device cards share | Settings Task 8 |
| `ActionsRow` | none; its buttons under `ACTIONS_LABEL` ("Actions · act at once, not staged", spec §5), a named group; `subject` and `verbs` (Settings Task 9: a section's own list, the row building "Paired devices · pair and revoke act at once", so no caller drops "act at once") | Settings Task 7 |
| `ActionsList` | none; `ActionsRow`'s list form (Settings Task 10; Quit's actions since the user's look): `ACTIONS_LABEL` over a list, `ActionsList.Item` (`title`, `detail`, its button as the child; its `data-*` on the row) each a bordered box, two side by side from 1440 and never more (`PAIR_COLUMNS`: 30rem at least each, issue #60), the button at the line's end and under the words on a short line | Settings Task 10 |
| `ScrollArea` | `place`: `hive`, `right` (the right column scrolls as one: the next-day strip, the Item or request panel and the Questions, so a tall panel on a short window cuts no card out of reach; each column's flex share, edge margins and padding, spec item 12; Ruling 2-R32 removed parity fix 3's `run`: the PR view fits its narrow column unscrolled); `style` (the hive's `--hive-width`); the caller's `data-*` on the scroller. A column that scrolls to the window's edges with no scrollbar (`scrollbar-none`, no width taken) and a 20px bottom fade in the page's colour, an overlay in a frame that clips nothing (never a mask: the glows stay whole), shown only while more lies below: by a scroll-driven animation on the scroller's timeline where the browser has one (`scroll-fade` in `index.css`, gated by `FADE_BY_SCROLL` in `model/scrollFade.ts`), else by the script's `data-more-below` (`useMoreBelow`, the rule `moreBelow`); it thins over the last 20 px of content; none on the phone, where the page scrolls | 3c fix round (the user's look, point 10) |
| `ScrollPage` | none: a screen of its own (the first launch's Machines and Repositories screens, a remote tab's "Set up Jarvis on the desktop first.") that scrolls as one page at every width. From the wide breakpoint, where `index.css` holds `html`, `body` and `#root` to the window and clips them, it is the window's height and scrolls its overflow (`overflow-y: auto`), across the window's whole width, so its scrollbar is at the window's edge and the screen's frame inside keeps its column; below it nothing applies and the page scrolls | issue #4 |
| `ChipToggle` | `tone`: `live` (board 6.3's `.chip.n`: muted words on the line's edge, cyan while open), `done` (`.chip.ok`: green words and edge on the success ground, D9); `expanded`, `onToggle`, `label` (its words, its name), `controls`: a chip among others that opens and folds a part of its own, ▾ folded and ▴ open after its words, 44px tall on a phone (the Batches list's batch chips, each opening its menu or its report, Ruling R19) | P3 Task 16 |
| `Report` | none; `Report.Head` (`title`, which names the region, in green Orbitron; `time` a mono caption), `.Tallies` and `.Tally` (`count` in 24px Orbitron in its `tone`: `success`, `idle` (muted), `danger`, over its `word`), `.Rows` (`label`) and `.Row` (`name`, `title`, `link`, `outcome`, each under a 1px rule; `children` below it), `.Hand` (`name`, `what`, `when`, `action`: a step a person did outside the flow, a row of the "Done by hand" list, with its Copy as RCA row; issue #154, not on the board), `.Reason` (a blocked Item's why in red and its `action`), `.Writes` (`why`, `writes`: an Item done without a PR's why, muted, and each write its Worker reported, a URL as a link; issue #90), `.Cell` (`ranOn`, `limit`: `within` muted, `above` red with "above the limit"; the cell an Item's Worker ran on, issue #107), `.Tokens` (an Item's tokens and each step's, muted on the same mono line; issue #96), `.Note` (`tone`: `success`, `attention`, `danger`, `idle` (muted: a report with nothing to do, P3 UI follow-up)), `.Actions` (right-aligned; two columns on a phone): board 6.3's batch report, a green-edged pane on the panel colour (D9) | P3 Task 16 |
| `StepCard` | `look`: `built-in` (default), `own` (a violet edge at its start); `selected`; `StepCard.Open` (`number`, `name`, `summary`, `tag`: the pressable part that opens the step's panel, `data-action="open-step"`), `.Aside` (its chips and control), `.Required` (the lock and `Required`, in place of the switch), `.Decides` (`decides`: `Auto` neutral or `You` gold, `tone` `staged` gold on its tint; with `onToggle` a button that changes in place, a 44px target below the wide breakpoint), `.Slot` (a dashed `+ YOUR STEP` row that does not open: a remote tab's "+ Your step · at the desktop"), `.AddSlot` (the dashed row as one button that opens the own-step editor at its point, `data-point`, `data-action="add-own-step"`, a 44px target below the wide breakpoint; P4 Task 14), `.Group` (`label`: a named group of cards under its caption; `note`: when its steps run, after the caption, board R.9): board 3.6's slim step card of the flow builder | user-flow P4 Task 13 |
| `DiffLines` | none; `label` (names the list), `lines` (each `mark`: `added` `+` green, `changed` `~` gold, `removed` `−` red, the mark's word for a screen reader; and `text`), `empty` (what the box says with no line): board 3.8's difference box in the boards' `.draft.mono` box (`draftBox.ts`), one line a difference: the flow file's card, Compare with default, History and Import | user-flow P4 Task 15 |
| `VerdictRows` | none; `label` (names the list); `VerdictRows.Row` (`number`, `name`, `own` (an own step: "Yours · <name>" in violet, board 3.7), `verdict` (`runs` Will run cyan, `asksYou` Will ask you gold, `skipped` Skipped muted, `dependsOn` Depends muted on a dashed edge: `chipBox`'s `verdict-` looks, 112px, one line), `why`, muted): board 3.7's preview rows under a 1px rule, the reason beside the chip at the wide breakpoint and under the name below it | user-flow P4 Task 15 |
| `Together` | none; words that wrap as one, a separator and the link after it (the setup card's "· open the flow builder"), `data-part="together"` | user-flow P4 Task 13 |
| `ResourceList` | none; board 3.13's resource panel: a list of machines, `ResourceList.Machine` (`tone`: `known` on the edge, `unknown` dashed on board 0.1's MACHINE DOWN red-dim edge; `aria-label` names the region), `.Head` (`name` bold, `platform` a muted `MonoChip.Tag`; its end, the room line (`RoomLine`) or the red line, at the right, under the name on a phone), `.Unreachable` (the red line), `.Note` (a muted line), `.Groups` (four abreast from the wide breakpoint, one under the other on a phone), `.Group` (`label` its caption, which names its list; `empty`, its word on a rule with no line; `note`, a muted line under) and `.Line` (a ruled row: `lead` mono at `leadWidth` `short` 48px or `wide` 76px, `text` that wraps (`face` `mono` for a machine's name), `note` muted in the body face after it (a container's image), `name` mono after it, `chip`, `size`, `aside` muted, `word` in its tone (`working` cyan, `held` board 0.1's held word, `idle` muted), then `path` (`PathText`) and `detail` under it). It holds no control: the panel only reports | bounded resources Task 14 |
| `RoomLine` | `look`: `inline` (in a line it shares: a resource machine's head, a card's column beside its steppers) or `ruled` (its own row under a 1px rule, board 3.9's unticked machine); boards 3.9 and 3.13's room line: "ROOM" (`Label`), then `disk` · `memory`, the part `low` names red; `RoomLine.Note`, the muted line under it that says why new work waits (`roomOf`'s words). The machine card and the resource panel share it | bounded resources Task 14 |
| `DeskList` | none; boards R.3 and R.4's desk (the Review desk, Task 14): a named, bordered column (`aria-label` required, `onKeyDown` for its keys), `DeskList.Top` (the head line: "Reading 26 of 27" and "Open cards on"), `.Section` (`label`, `note` (desktop only), `noteTone`: `muted` (default) or `attention` (gold: board R.7's "5 approved, 2 failed.", Task 16), `action` at its end: a part's ruled line on the panel ground), `.Fold` (`label`, `note`, `expanded`, `onToggle`, `controls`: the same line as a toggle with a chevron, AFTER YOUR ANSWER), `.Rows`, `.Row` (`title`, `place`, `line` (desktop), `phoneLine`, `word`, `actions`, `focused`: gold tint and a gold edge at its start, `onPress` with `pressLabel`: the title and line as one button, 44px tall on a phone; three columns on a desktop, stacked on a phone), `.More` (a muted line after a part's rows), `.Keys` (the keys line at its foot, desktop only) | Review desk Task 14 |

Notes:

- `Pressable`: always `type="button"`. A hex cell is a toggle, so `selected` is
  its `aria-pressed`. A phone fold (`TODO ×n`, `MERGED ×n`) is a hex too, a disclosure: it
  takes `aria-expanded`, no `selected` (Remote B Task 8). `variant` takes no `tone`: a hex's ink is its cell's state. The ring
  and the outline are not variants: the `HexCell` around it draws them (`.cell-frame`, `.cell-<state>` in `index.css`).
- `OptionRow`: a Question's option: the button of an open card (it answers when
  pressed, so no `aria-pressed`; `recommended` and `chosen` are state) and `OptionRow.Static`, the
  read-only `div.opt` of an answered card opened from its row (Ruling 8c), a recipe of its own
  (Remote B Task 8): no pointer and no hover, the answer cyan and tagged ANSWER, the rest muted
  behind a dashed edge, so nothing on it looks pressable. An open row is boards 6.2 and 6.5's `.opt`
  (parity fix 8): on the card's own ground, its letter and words centred, no circle; every letter is muted (`.opt .l`), the recommended row says so by its gold edge and its RECOMMENDED tag. `OptionRow.Group` and `OptionRow.Radio`
  (3c fix round, the user's ruling "if the options are fixed, indicate them as such with radio
  button groups"): a choice's options as a `radiogroup` of `radio` rows (the role says it to
  assistive technology; since parity fix 8 no dot draws it, as the boards draw none), one tab stop (`initial`, then the last focused), the arrows, Home and End moving the focus
  only: choosing sends the answer, so Space, Enter or a press chooses, never an arrow.
  `OptionRow.Why` (issue #25) holds the recommended row and, at its line's end, the ? of `Help` (issue #61), whose
  popover shows the reason, in the text's colour, over its evidence in mono. The ? is the row's sibling (a button holds no
  button), so the row is 48px narrower than its siblings, and in a group the arrows still move between the radios only.
- `Card`: an `article` named by its `Card.Title` (`useId`). `Card.Head` shows the label and the
  time, both in the kind's colour; the label's first word is the kind's (`ASK_WORDS`, its cell's word, R17), and no card has
  a lock or a left rule (board 5.10). `Card.Command` is the focusable, selectable code box of what the
  user approves, 16px on a phone (P3 D3, as the Always field: a phone browser does not zoom). `Card.Actions` gives Allow and Deny 120px each, half the row each on the phone;
  a choice card's lone "I need to clarify" sits in one too (its `data-part` hook passes through). `Card.Status` is an open Question's
  state under its head ("waiting for you"), a mono line in the attention tone whose `data-status`
  names the state; it is new in the app. `Card.Box` (`aria-label` required, a `role="group"`) is a part of a gold card in
  its attention edge where the card asks for one more thing: the permission card's Always field (user-flow P2 Task 12).
  `Card.MonoLines` is a field's lines of evidence in mono, a line each and unboxed (board 5.6's REPORT card, user-flow P4
  Task 17). The kinds `report` (cyan, board 5.6) and `design` (the plan's violet, board 5.7) are the ends of a Research
  and a Brainstorm flow.
- `TextArea`: `note` is the QA card's red-bordered fail note (Task 8, Ruling 8b); `field` is the
  add dialog's request text, at the UA's `normal` leading. With a `TextArea.Adornment` it sits in
  the `.text-field` box and the adornment takes its bottom right, over the resize grip, so the field
  stops resizing and its text keeps clear of it. `code` is prompt text the user owns (the
  Skills editor until user-flow P4): the mono face, at least 20rem tall at the wide breakpoint, 15rem to 20rem below it
  (so it fits a phone over the Apply bar), lines wrapped as typed, no Markdown preview.
- `TextField.Adornment` and `TextArea.Adornment` are one slot (`adornment.tsx`) that adds no
  element: the control is the box's own child. The host places it, inline after an input, or at a multi-line field's
  bottom right (`TextArea`'s box places its `button` child). `box` takes the box's
  `data-attach-scope` and its paste and drag handlers (`FieldBoxProps`).
- `Dialog`: a native `<dialog>` opened with `showModal()`, so the page behind turns inert and the
  dialog holds the focus; it stays in the page while closed. Every close
  (Escape, Cancel, a sent form) focuses `returnFocus`, since Chromium would return the focus to
  whatever held it before and a macOS mouse click does not focus the opener. A close the dialog
  makes (Escape, or the caller's `open` set false) is finished in the same task: off the stack,
  reported, and the focus given back; only a close the browser makes (a back gesture) finishes in
  the `close` event, which a close the dialog finished ignores, as it does any that comes once the
  dialog is open again (a flag per showing, so a lost event swallows no later close). `onClose`
  reports a close the dialog made itself (Escape) or the browser made, never one the caller made by setting `open` false. It
  is named by its `Dialog.Title`: a Dialog without one throws, as does a part outside a Dialog.
  `Dialog.Error` is an alert, hidden while empty.
  `Dialog.Body` is `Dialog.Form`'s column without the form, for a dialog with no fields that opens
  inside another dialog's form, where a second `<form>` would nest (Ruling 17b).
  `Dialog.Section` is a titled part of the column, a `section` named by its title: a `.label`
  caption by default (a dialog's parts), a screen's head with `look="page"` (Settings'
  sections, below).
  `size="page"` is a screen of its own (Settings): `Dialog.Head` (the title and Close, across the
  top), `Dialog.Nav` (a `nav` the caller names, or `role="none"` around a `nav` of the caller's own such as `SectionNav`: the rail, beside the main and the full height under
  the head at the wide breakpoint), `Dialog.Main` (a `main`, the one scroller, at its top on each
  open: it must be a direct child of the dialog, which finds it as `:scope > main`) and `Dialog.Foot` (the Apply bar, under the main; below the breakpoint pinned to the column's
  foot, since only the main scrolls). Below the breakpoint the parts are one column in their order:
  a phone's first screen puts its list in `Dialog.Main`, not in `Dialog.Nav`, which does not scroll
  there. The dialog never scrolls itself, by a script or a focused field either (`overflow: clip`;
  `Dialog.Main` is `relative`, so a visually hidden label far down it scrolls with it), and its layout is behind `open:`, so a closed one keeps the
  UA's `display: none`.
  `Dialog.Back` is a `page`'s second screen below the breakpoint (Settings' section on the phone),
  in `Dialog.Head` beside Close, so it never scrolls away, with `Dialog.Title look="hidden"` still
  naming the dialog: Back (an `IconButton`, the bordered 44px `BackIcon` chevron named Back,
  carrying the caller's attributes and press) and the screen's `h3` heading in the title's face, `tabIndex=-1` with no ring, which the
  caller focuses through `headingRef` when it opens the screen.
  `Dialog.Section look="page"` heads a screen: its `h3` (20px, hidden below the breakpoint where the
  head bar names the screen unless `titleShown="always"`), its `lead` (with `help`, issue #6: a ? at the
  lead's end, "Help: <title>", shows it in a popover, `Help`, issue #61), and a read-only section's
  tag and line (`data-part` `read-only-tag` and `read-only`; a gold bordered box on the phone).
  `onCancel` is asked when the user asks to close this dialog, never one opened over it (its
  question, which takes the next Escape): `false` keeps it open, so the caller asks first; `true`
  lets it close, and `onClose` reports it. Chromium lets the page refuse a native `cancel` only once
  per user activation, and an Escape is none, so a second Escape in a row would close it unasked:
  every Dialog answers Escape on the key itself, with or without `onCancel` (the topmost open one,
  the key's default prevented, so no close request is made). Another close request (a back
  gesture) goes through the native `cancel`, refused while the browser allows. An Escape that ends
  an input method's composition (`isComposing`) is the field's, and a held Escape's repeats
  (`repeat`) ask nothing: the first closes the question on top, the next would reach the page.
  A repeat's default is prevented all the same, so the browser makes no close request of its own.
  The open Dialogs are a stack, kept under StrictMode's second run of effects too.
  A `page` dialog and a question mounted open in the same render stack in the wrong order under
  StrictMode: a question mounts after its page has opened.
  `Dialog.cancel.test.tsx` is a file of its own, so no press of another test gives it
  an activation.
- `Pane.List` and `Pane.Row`: the `ul` of a Settings section's rows and one row, a `li` holding a
  `div` pane (Ruling C25: every section's rows are the same rows, Hosts' among them). The `li` is `min-w-0`, so a row's
  input never widens the list's grid column past a narrow dialog.
- `Segmented`: a labelled radio group (`role="radiogroup"` named by its `Label` caption, each option
  a `button` with `role="radio"`): the checked option is the one tab stop, and the arrow keys move the
  check and the focus, wrapping at the ends. The options wrap on a narrow dialog. Settings'
  Repositories section gives each of its twelve settings one, its label `hidden` (the setting's row
  names it, still the group's name).
- `Tabs`: a `tablist` named by `label` for any number of entries (Settings' repositories, where
  `Segmented`'s two or three cannot carry them): each a `tab` button with `aria-selected`, joined to
  its neighbour in `Segmented`'s look, the selected one the one tab stop in the accent on its tint.
  The arrow keys, Home and End move the selection and the focus (selection follows focus); a value
  no tab holds (a repository that left) leaves the first tab the tab stop. A tab selected by the
  caller is scrolled into the list's view (the list scrolls, never the page). The tabs
  stay on one line and the list scrolls sideways inside itself when they do not fit (the phone),
  never the page; its focus ring is inset, as the list clips. A `data-*` key of an option (a
  repository's `data-repo-tab`) goes on its tab. The panel is the caller's.
- `SectionNav`: Settings' sections from the registry's rows, a `nav` (`data-part="settings-nav"`,
  named "Settings sections"): the search field (`data-part="settings-search"`, a `searchbox`
  captioned SEARCH in the rail; Escape clears its text and stops there, and in an empty field goes
  on to the dialog), Changed from default (`data-section="changed"`, its count in the
  attention tone; a CHANGED chip beside the search in the list), then each group's caption over
  its rows. A row is a button (`data-action="open-section"`, `data-section`): its 14px label with
  one mark's mono tag (STAGED with the count, NEEDS YOU, READ ONLY) and its mono state line (muted,
  `good` green, `danger` red). `rail` is 300px on the panel with a right edge, each row 52px at
  least with a left edge for its mark (danger, attention), the current one `aria-current` and
  filled with the accent, every word on it dark, pressing to the pressed step; `list` is the
  phone's first screen, each row a card of 60px at least with an arrow, edged and tinted by its
  mark, the current one edged in the accent. The others press to the tint. `SectionLink` is one
  section as the list's card outside the nav (Search's sections, Settings Task 6), the same
  `open-section` button.
- `SettingRow`: one setting in a Settings section, 64px at least over its bottom edge: an optional
  mono crumb ("REPOSITORIES › acme/demo"), the 14px semibold label and the mono 12px mark line
  (`default` muted, `set` the accent, `staged` gold with `data-part="staged-mark"` and the row on
  the attention tint); on the right Use default (`data-action="use-default"`, named "Use default
  for <label>", only with `onUseDefault`) and the control. A control row is a `group` named by its
  label; it wraps, so on the phone a control too wide for the text's line goes under it, and
  `stacked` puts it there at every width, the row's width. A control row its caller makes focusable
  (`tabIndex={-1}`: Changed and Search move the focus to it, Settings Task 6) shows the inset ring;
  `landed` (the row such a link just opened) marks it `data-landed` with the accent's inset edge,
  a static mark the caller takes off, since a mouse press shows no focus ring there.
  With `onOpen` and no control it is a link
  row (Changed and Search, Ruling SP-8): the words and an arrow are one button, Use default a
  sibling (a button never holds a button). A `fill` row (issue #5) is a grid on its card's columns
  (`SettingRow.Grid`, the width container its rows ask, `@3xl`): on a wide card the words (12rem),
  the field, a line's action (`SettingRow.Line`), the chip and Reset, 16px apart, a column no row
  fills taking no room, every part on the row's first baseline (the name, the field's first line
  of text, the chip, Reset and Remove read as one line); on a narrow card the words, the control
  under them, then the chip and Reset on one line, Reset at its end (board P1-T-B on the phone).
- `ApplyBar`: Settings' staged changes (`data-part="apply-bar"`), a region named by its heading,
  76px at least with a 2px top edge in its mode's colour: `staged` gold on the attention tint ("2
  changes not applied", Discard outlined and Apply 2 filled in gold), `applied` green on the panel
  ("2 changes applied", Undo outlined in green while `undoable`, none when nothing can be sent back),
  `undone` green with no button but Dismiss (an Undo's result: "1 change undone · 1 kept", what it kept in gold
  notes), `failed` red on the danger tint ("The engine refused 1 of 2", its notes in red, Discard
  and Try again). `onDismiss` (the user's look; none by default): an `IconButton` named Dismiss with
  its tip (`dismiss-settings-bar`), after the buttons in the DOM and on a desktop, beside the heading on
  the phone by the grid's placement alone; the bar's content takes its whole width, as
  `Dialog.Main`'s does (issue #60), and its heading takes a focus by script (`tabIndex=-1`); Settings passes it only for `applied` and `undone` with no run waiting, and it hides the
  bar, its Undo too, leaving the change applied. The heading and the notes (`data-part="reason"`, one per line) are the caller's
  words, from the model. The changes read "label: from → to" joined by " · ", a
  consequence in gold in brackets, a `gone` one "label: no longer applies". The buttons carry
  `discard-settings`, `apply-settings` (Apply and Try again) and `undo-settings`; on the phone they
  are equal columns under the words, 48px tall. While `busy` Apply (or Undo) says it is applying,
  `aria-disabled`, and Discard stays live (Ruling SP-10). Its buttons are its own recipe: no other
  screen has a gold or green action.
- `ReasonList`: why a write was refused, the engine's reasons one per `li`, in the danger `Banner`
  as an alert; it renders nothing while there is no reason.
- `ConfirmDialog`: a yes or no question, the explicit variant of `Dialog`: `Dialog.Body` with the
  title, then Cancel (or `cancelLabel`'s words: "Keep editing") and the confirm button, `primary`,
  or with `tone="danger"` the danger look (Discard, Remove, Revoke, Forget). Escape is Cancel (`onCancel`); a confirm
  closes when the caller sets `open` false. It holds no form, so a Settings section asks it from
  inside Settings' form.
  React drops `autofocus`, so a dialog whose field must start focused focuses it once open.
- `Switch`: a `button` with `role="switch"` and `aria-checked`; the track (`aria-hidden`), then
  the mono label and the muted detail, which name it together (or the caller's `aria-label`: the
  Remote HUD's switch is named by its setting, its label the word Off or On); with no `detail`, no
  element for it. `tone="staged"` wears gold, its value waiting for Apply. The whole row on the phone.
- `Stepper`: the caption, then the box (with `labelLook="row"` beside it). `kind="readout"` is the start screen's: a `span.label`
  caption names an `<output>` (`Stepper.Output`), which only the buttons change; a part of the
  other kind throws. A button is disabled at its bound, and the pressed one
  hands the focus to the value as it turns disabled; Arrow Up and Down step the value, a
  read-only `spinbutton` a form reads by its `name`. The caller gives each part its `data-*`; a
  caller's `onKeyDown` runs before the arrow keys, which step unless it prevented the default.
  On the phone its box is 160 by 46, so the buttons and the value are 44 tall inside its border.
- `QaTest`: a shut test is a button (`aria-expanded="false"`) that opens it; it sets its own
  leading (Ruling 5d). Pass, Fail and Not testable are toggles (`aria-pressed`); Not testable
  (issue #82) wears the muted tone, as nobody acts on it.
  `QaTest.Result` is an answered plan's test, whole and read-only: nothing to press, its verdict
  word ("Not tested" without one) and its note with its line breaks. A shut or answered test shows
  the note of any verdict: red on a Fail, muted on a Pass or a Not testable.
  Issue #67: `QaTest.Automated` is one test's automated QA result (its verdict word in the
  verdict's tone, the evidence line, the screenshot's thumbnail the caller passes), edged in the
  QA colour, under a shut row (the row's `children`, outside its button) or in an open test;
  `QaTest.Run` is the card's run state line, a `status`.
  Issue #95: a shut kept test names where its pass was given (`kept`, a muted mono line under its
  title, as an open test's meta line); `QaTest.Why` is an open test's reason to run (again), a
  muted mono label over the QA author's sentence.
  Issue #84: `QaTest.Ready` is the card's QA server readiness line, a `status` too.
- `Button`: `aria-disabled="true"` looks disabled but keeps focus and clicks. A press whose result
  takes a round trip says so from the press on, with no prop of its own: the caller holds a
  `useSendLock` for it and shows `aria-disabled` (or `disabled`, where nothing returns the focus to
  it) and a word for the wait ("Rescanning…", "Revoking…", "Testing…", "Stopping after this wake"),
  and its handler sends nothing while the lock is held.
- `TextField`: disabled, its text is muted and the pointer is `not-allowed` (a remote client's
  desktop-only field, Remote B Task 7). `look="line"` is the start screen's scope line (48px, mono 16px, the column's
  width, never boxed); `labelPart` puts a `data-part` on the caption the page rewrites. At the UA's `normal` leading (Ruling 5d). It renders its
  label, input and error as siblings, so the caller's layout places them; the input sits in a
  bordered box only when it has an adornment. A `hidden` label sits with its input, in the box
  when there is one. `TextArea` shares the `Adornment` slot.
- `FilePicker`: the one hidden `<input type=file>` (`data-part` is the input's hook) and its
  `Trigger`, the borderless 44 by 42 paperclip (`.clip`; 44 by 44 on the phone), which opens it. The input's value is
  cleared after each pick, so the same file picked again is a change again. `IconButton` is the
  bordered square of `.btn.settings`, a different shape.
- `bareIconControl` (`bareIconControl.ts`) is the one recipe of the borderless 44px icon
  controls, `FilePicker.Trigger` (`clip`) and `FileChip.Remove` (`remove`): the inset focus ring
  is theirs once. Each takes its name's tooltip as an `IconButton` does.
- `Tooltip` (`useTooltip`, Ruling I-6): the name of an icon-only control, shown under a hovering
  mouse and on a focus that follows a key (the page's last input was a key: `:focus-visible` alone
  shows it after a mouse close on macOS, where a click leaves the focus in a text field and the
  Dialog then focuses its opener by script), never on a tap, so a phone never shows one. A tip that
  only says its trigger's name is not tied by `aria-describedby` (a screen reader would say it
  twice). It hides on leave (unless a key's focus showed it), blur, a press, a scroll, a resize or
  when its control turns disabled. Escape hides it, a held Escape's repeats do not, and the key goes
  on to the page: a tip the user never opened is no layer of its own, so inside a `Dialog` one
  Escape still closes the dialog. It is a
  `popover="manual"` element in the top layer, so no scroll area, transform or modal dialog clips or
  covers it, placed from the trigger's box once shown (4px under it, or over it with no room; centred
  and kept 8px inside the window); without the popover API the same `position: fixed` element shows
  by `hidden`. The tip renders beside its trigger (a fragment), shut it takes no box and no gap.
- `FileChip`: a picked file waiting to be sent. Its box is the start screen's chip
  box (3px by 8px padding, mono 12px), so a chip with its
  42px Remove stands 50px (52px on the phone, its Remove 44px). While it uploads it has no Remove
  and a bar sweeps its bottom edge (a still bar under reduced motion). Its name is its stem and
  its extension: the stem cut with an ellipsis on one line on a desktop (whole in its tooltip), the
  extension always shown. On the phone, which has no hover, a picture's stem stays cut (the viewer's
  title holds the whole name) and another file's name shows whole, broken only after a separator.
  A picked picture's `thumbnail` takes the icon's place and stands the chip 52px on every width.
- `ImageViewer`: a raster image's thumbnail, a button named "View <name>", and the viewer it opens:
  a `viewer` `Dialog` (no second dialog mechanism; a `page`, the whole window below the wide breakpoint) titled by the file's name, the image at its natural
  size and fitted to the main, and Save (`TextLink.Download`) in its foot. Escape, Close and a close
  the browser makes (the phone's Back) close it, the focus back on the thumbnail; it holds no form,
  so it opens over the add dialog, whose next Escape is its own. It shows the URL it is given
  (a sent file's blob URL, a picked file's object URL): no second read. Bytes that do not decode
  turn the thumbnail into the picture icon and the viewer into a refusal, Save kept. Which files take
  it is the model's (`pictureOf`: raster types only); an SVG's thumbnail is `ImageViewer.Still`, an
  `<img>` alone, which runs no script and opens nothing.
- `OwnerChip`: the HUD has three chip shapes, and a `tone` axis cannot carry a shape
  (Ruling 6a). `OwnerChip` is one: the hexagon-ended chip on a tone's tint (`.owner-chip`). The
  attachment chip is `FileChip` (Task 10); the bordered mono chip of the start screen's workflow
  line (`.chip`, `.chip.gold`) is `MonoChip` (Task 12), also the square owner chip of the PR view's
  next move as `MonoChip.Owner` (board 6.4, Rulings 2-R19 and 2-R28: JARVIS, REVIEWER, CI, YOU). `FileChip` and
  `MonoChip` share one box recipe, `chipBox.ts`.
  `Ink` is a span in a tone's colour inside running text. `StateChip` is the square chip at the end
  of a message's history line. All three take their tones from `TONES` (`tones.ts`).
- `FoldToggle`: an icon-only 44px hit area around the 24px +/− box, named by `label` ("Show
  history"); the focus ring and hover are the box's.
- `Help` (issues #6 and #61): help that works on a computer and a phone. Issue #6 made it a fold that
  opened its words in the page under what it explains, on a press only; issue #61 (the maintainer: "it
  should immediately show in the tooltip/popover the explanation instead of on click and below") made
  it a popover in the top layer, placed as a `Tooltip` is (`placeBeside`): a hovering mouse or a key's
  focus shows the words at once, and nothing in the page moves; a press (a tap on a phone, which has no
  hover) keeps them open, and the pointer can travel onto them and select their text. The words stay
  in the page while shut, tied to the ? by `aria-describedby`, so a screen reader reads them.
- `HeadToggle`: the worded disclosure of a head row ("Message gh-101" in the history head): the
  words sit in its 24px bordered box, which turns cyan and tinted while open, and its 44px tall hit
  area adds no height to the row. Not a `FoldToggle` look (Ruling 11b): that box holds only + or −,
  this one holds the words, and its name may
  say more than the words show (a phone drops the agent's name).
- `ListRow`: a closed Question's one-line row (Ruling 7b): `ListRow.Head` is the toggle with the heading, relay
  and answer, `aria-controls` naming the detail while it shows; `ListRow.Detail` renders only while
  expanded, and unfolds only when the head's click opens it (a row kept open that mounts again does
  not replay it, Task 13). Its first consumer is `QuestionRow` (Task 8). Its `tone` is the model's
  `questionRow(…).tone`, the tone of the card the row opens to (`questionTone`): the row wears that card's frame
  (`questionFrame.ts`, `QUESTION_FRAME`, which `Card` wears too) with its heading and mark in the tone, on the
  panel's ground, never the card's tint, so it still reads as a closed row (the user's look at 3c). `plain` is a
  row that is no Question's. A relay too long to sit beside the heading wraps to its own line under it.
- `Button` `link` and `attention`: the brief's More and the elsewhere line's Item names. `attention` sets the
  14px size and 1.5 leading (Ruling 5d).
- `TextLink` and `Badge` follow a link through `open` (`follow.ts`): the webview never navigates.
  `TextLink.Download` is the one link that does not: an attachment's blob URL, saved by the browser
  (`download`), with the same colours, phone hit area and pressed look.
