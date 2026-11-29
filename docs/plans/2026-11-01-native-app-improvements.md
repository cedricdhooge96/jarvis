# Native app: improvements over the old page (phase 3c, before phase 4)

Changes the user asked for during the Plan B acceptance on the Mac (2026-11-01). Each one makes the app behave or look differently from the old artifact page on purpose.

**When:** phase 3c, after phase 3 (which deletes the old page and its parity harness) and phase 3b, and before phase 4 (distribution and Windows). The user said: "Feel free to put that before the windows phase as improvement. Same can be considered for any other improvements that are different compared to the current behavior."

**Why not now:**
- Until phase 3, the parity rule binds the HUD to the old page, so every one of these changes would need its own exception in the harness.
- After phase 3, there is no old page to match.
- Trade-off: the user sees these later. Rejected alternative: doing them now with a growing exception list, which would turn the parity gate into a list of opt-outs.

**Exception:** a defect that the old page shares but that blocks use is fixed when found, not deferred. None of the items below blocks use.

## Corrections of 2026-11-11 (the list against the code at main e005b8c)

The list was written on 2026-11-01 and 2026-11-04. Since then the old page, its parity harness and `scripts/` were deleted (phase 3), and the phone layout, the remote HUD and the Settings redesign came. What that changes:

- **Item 4:** on macOS the notification is the shell's own `UNUserNotificationCenter` layer, not the plugin; on Linux and Windows it is tauri-plugin-notification, which reports a click only "as far as the notification server reports it". The engine's `notify` frame already carries the Question's id; the shell drops it. A remote tab gets no notification.
- **Item 5:** a sent attachment already shows a thumbnail (a click downloads it). What is left: a thumbnail for a picked file that waits to be sent, and the viewer dialog.
- **Item 7:** `ListRow` is now used only by a closed Question's row (`QuestionRow`); history and requests use other primitives.
- **Item 13:** no "Task 19 report" exists. The mapping is made in this phase and shown to the user before it lands (the plan's Task 11).
- **Item 14:** `board-read.mjs` is gone; the rule is `engine/src/domain/board.rs` `priority_order`, pinned by `fixtures/port-cases/order.json`.
- **All visual items** are also checked at 390 px (the phone layout), which the list predates.
- **Plan:** `docs/plans/2026-11-11-native-app-improvements-plan.md`.

## Items

1. **QA is its own type with its own colour.**
   - Today a QA plan takes over its Item's cell as QUESTION, in gold.
   - Change: a QA plan gets its own cell word, QA, and a colour distinct from QUESTION (gold), PERMISSION (cyan), BLOCKED (red) and MERGED (green). The colour carries through the cell, the card frame and the QA rows.
   - Colour: **orange, `#ff8c42`** (tint `#1f1008`), proposal 4 of https://claude.ai/artifact/9S9rDxzBYNrVeGnVgL7bTN, picked by the user on 2026-11-01. It goes in as a primitive (`--color-orange`) and a tint, plus the semantic pair `--color-state-qa` and `--color-state-qa-tint` (Ruling 19g: tints are hand-picked, not derived). Changing it later means editing that pair.
2. **QA card alignment.** In a QA row, the status ring, the `QA1` id and the title are not on one line, and the steps, the EXPECTED box and the Pass/Fail buttons do not share one left edge with the title. Lay the row out on one grid.
3. **Permission card fact rows.** The labels (REASON, IN) sit higher than the first line of their values. Align each label with the first line of its value. Check every fact list built on `FactList` the same way.
4. **A notification click opens what it is for.** Clicking a macOS notification for a Question, or for anything else tied to an Item, shows the window, selects that Item and opens its card or panel.
   - Today the click only shows the window.
   - This needs the Item and Question ids in the notification, and an event from the shell to the HUD.
5. **Image attachments as thumbnails.**
   - Today an attached image shows as a file chip (`image.png 241 KB`), in the add dialog and on cards.
   - Change: show a small thumbnail, and open the full image when it is clicked (a viewer dialog, closed with Escape).
   - Other files keep the chip.
6. **Motion that the Mac acceptance can see.**
   - A seeded store is static, so a cell flip, a card entering and the working animation can't be watched on the installed debug build.
   - Change: a debug-only tray item, beside "Simulate a question", that plays a short scripted sequence of changes. For example, an Item moves from working to review, a Question arrives, and a worker starts. The sequence is built from `dev.apply` patches.
   - Like the other debug seams, it is left out of release builds.

7. **Folded history rows sit high.**
   - A folded row such as `+ DISMISSED · DEMO-101 · 18:15` keeps its text at the top of the 44 px row, with the spare height below it.
   - Cause: `ListRow`'s head has `min-h-11` (the 44 px touch target) and `items-baseline`, with `py-2`. A one-line head is about 36 px tall, so 8 px are left below the text. The old page draws it the same way, which is why parity passes.
   - Change: centre the head's content vertically in the row while its parts keep one shared baseline. This applies to every `ListRow` (history, answered Questions, requests).

8. **Sound is on by default; the user's choice is remembered.**
   - On the very first launch, with nothing stored, sound starts engaged.
   - If the user turns it off, that choice is stored and kept on every later launch, as it is today. Only a missing value means "on".
   - Sound and notifications are separate: turning sound off doesn't stop notifications (item 10).
   - The user (2026-11-01): "By default always start with sound on if it's the first time and remember the choice should someone have disabled it. (this shouldn't disable notifications though, that could be something else."
9. **The sound toggle moves next to Settings, as an icon.**
   - Today it is a worded Engage control.
   - Change: it becomes an icon-only button beside Settings in the header: a speaker icon when on, and a muted speaker when off.
   - It is built from the `IconButton` primitive, with an `aria-label` and `aria-pressed` that say its state.
10. **A notifications toggle, as an icon.**
    - A second icon-only button beside it: a bell when notifications are on, and a struck-through bell when the user turned them off.
    - The choice is stored by the shell, which decides whether to notify (`should_notify`), so it holds while the window is hidden. The HUD reads and sets it through a command.
    - The choice is independent of sound (item 8).
    - On the first launch, notifications are on, matching today's behaviour.

11. **Tooltips on icon-only buttons.**
    - Every icon-only button shows a tooltip on hover and on keyboard focus that names its action and state, e.g. "Sound on: click to mute" or "Notifications off: click to turn on". That covers sound, notifications, Settings and the paperclip.
    - The tooltip is a primitive in `ui/src/components/ui/`, not the `title` attribute: `title` gives no keyboard focus and has a delay we can't style. It is wired into `IconButton`, so no icon button ships without one.
    - The user (2026-11-01): "Add tooltips".

12. **Scroll areas reach the window edge; glows aren't clipped.**
    - Today the page has 32 px of padding (`px-8 py-5` on the root grid in `App.tsx`), and the hive and the right column scroll inside it (`overflow-y-auto`). The result:
      - a hover or selection glow on an edge cell is cut off at the scroll box (the left edge of TODO demo-102 in the user's screenshot);
      - scrolled content stops short of the window, leaving a black band where the padding is.
    - Change:
      - the hive column and the right column (cards, questions) become scroll areas that run to the window edges, top to bottom;
      - each scroll area carries the padding itself, inside, so content scrolls under the window edge;
      - the padding inside the scroller also leaves room for the glows.
    - The header keeps its padding. The phone layout (one column, whole-page scroll) needs the same treatment for its page scroll.
    - The user (2026-11-01): "when the hive is bigger than the space (e.g. it's scrolling) that it shows until the window end but has padding (like now) of its own. So that it keeps going. Same for questions."

13. **Sizes snap onto Tailwind's scale.**
    - Task 19 left every off-scale size (13 px and 15 px text, odd letter spacing, paddings off the spacing scale) as an arbitrary utility, because snapping it would move pixels while the parity harness still binds.
    - Change: move each one to the nearest Tailwind default (text, tracking, leading, spacing, radius), and invent no custom scales. Task 19's report lists each value with its nearest default.
    - The user (2026-11-01): "move them towards the Tailwind sizing first, dont invent multiple spacings, keep to whats there as it's a good and well-build standard set."

## Before 3c: the semantic token layer (Plan B Task 19)

The user asked for proper tokens, so that colours and spacing change in one place. The house rule is the Tokens section of `.claude/rules/ui-components.md`, with the vendored `design-system-patterns` skill.

The refactor gets every component to read semantic tokens, and the model to return meanings instead of colour names. It changes no value, so it is done now, as Plan B Task 19: the parity harness proves that nothing moved. Item 1 then adds `--color-state-qa` and the QA tone.

14. **Items with no priority dispatch last.**
    - Today `board-read.mjs` compares priorities with `localeCompare` and uses `~` for "no priority", which ICU sorts before digits and letters, so an unprioritised Item dispatches before a P0. The engine ports this exactly (Board exact).
    - Change: an Item with no priority sorts after every priority.
    - The user (2026-11-02) kept the script's order for now and moved the change here, with the other deliberate changes.

15. **A starting Worker has its own look.**
    - Today the engine writes the Worker as `working` when it decides to start it, and the real `claude` takes about 2 to 3 s more to boot: for about 1.8 s its row has no pid and `status: null`, then `status: idle` while it boots, then `busy` (checked 2026-11-04, the phase 2 spec's Verification claims). The HUD shows "a worker is on it" for all of that.
    - Change: a `starting` state from the engine's start decision until the row's first `busy` turn, which also covers a failed start that is tried again. The hex and the card take the working colour with a slow opacity pulse, and the next line reads "starting a worker". With reduced motion: no pulse, the text only.
    - The user (2026-11-04) asked for it during Plan 2A and placed it here, with the other changes to the old page's look.
