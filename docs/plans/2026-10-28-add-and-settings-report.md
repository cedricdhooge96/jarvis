# Add tile, settings, item history and type: report

Branch `feat/add-and-settings`. Measurements: `test/render.spec.md`, section "Add tile and settings".

## A. Add tile (`feat: add tile for issues and free text`)

- Hive slot 0 is an `ADD` tile (a plus mark and `ADD`, muted; a cyan ring on hover and focus). It never sorts. The pending and rejected requests follow it, then the items in rank order.
- A native `<dialog>` holds a required textarea ("Issue URL, #number, or a description"), a repository field and the Add and Cancel buttons. The repository defaults to `acme-corp/frontend` and is kept in local storage inside try/catch.
- Escape and Cancel close the dialog, and the focus returns to the tile.
- Add writes `requests/<ms>-request` with `{kind, repo, text, status: "pending", note: null, createdAt}` through `set`, under the in-flight lock. `kind` is `issue` for a GitHub issue URL or `/^#?\d+$/`, else `text`. After the write the page says "Noted, sir".
- Requests in the hive: an accepted one disappears; a rejected one is a red cell. Its selected panel shows the note and a Dismiss button that deletes the doc.
- Pure functions in `hud.js`: `requestKind`, `requestPayload`, `requestId`, `shownRequests`, `requestCell`.
- `schema/samples/request.json` and a `requests` row in the data model table are added.

## B. Settings (`feat: settings dialog with the worker cap`)

- A cog button (inline SVG, `aria-label="Settings"`) sits right of Stop. On the phone it is in the header row.
- The cog animation is the frontend repository's: `apps/web/src/components/header/profile-menu.tsx:166` uses `transition-transform duration-200 ease-out motion-safe:group-hover:rotate-45`. The page turns the cog 45° in 200ms ease-out on hover and keyboard focus, and keeps it still under reduced motion.
- The dialog has one control, "Agents working at once": a number from 1 to 4, step 1, required. Its value comes from `settings/current` (2 when the doc is absent). The note "Jarvis applies this at its next wake." is shown.
- Save refuses any value that is not a whole number from 1 to 4 (`parseMaxWorkers`). The browser blocks the submit through `min` and `max`, and the page checks the value again.
- Save reads the doc with `get`, then calls `update` when the doc exists and `set` when it does not. It says "Noted, sir", closes the dialog and returns the focus to the cog.
- The cog is disabled without a database or write access.
- `schema/samples/settings.json` and a `settings` row in the data model table are added.

## C and D. History and type label (`feat: item history and type label`)

- The item doc gets `type` and `history [{at, line}]` (newest last, at most 30). Both are in the sample and in the data model row.
- The TLDR panel head reads `TYPE · repo-n` (`itemTypeLabel`: the type in upper case, `ISSUE` without one). A question card's TLDR box label reads `TYPE TLDR`.
- Under the TLDR text, a History strip shows the last 8 lines (`historyLines`) as `hh:mm line` in mono, the newest at the bottom. At 1200px and wider the strip scrolls inside the panel (8.5em) and scrolls to the newest line when its content changes, not on every render.
- A request cell's one line reads `Requested hh:mm`; this replaces the earlier first 24 characters of the text.
- The a3 spec's TLDR panel and question-card lines are updated.

## TDD

| Commit | RED | GREEN |
| --- | --- | --- |
| A | hud.test.js stopped at import; 10 page tests failed | 238 pass |
| B | hud.test.js stopped at import; 5 page tests failed; then 2 tests for the disabled cog in the null-db and read-only cases | 247 pass |
| C, D | hud.test.js stopped at import; 7 page tests failed; the scroll test fails without the change | 257 pass |

Three older position tests moved one slot, because the add tile takes slot 0.

## Browser checks (HeadlessChrome 156)

- Add: Enter on the tile opens the dialog as a modal with the focus in the textarea. Escape closes it and returns the focus to the tile. Add writes the doc and stores the repository. An empty text keeps the dialog open.
- Settings: the cog turns 31° at 100ms and 45° at 350ms. A value of 5 sets `rangeOverflow`, and nothing is written. A value of 3 writes `{maxWorkers: 3}`, and the dialog opens again with 3.
- The page height still fits the viewport at 1440x900 and 1440x720, and the 390 page has no horizontal scroll.

## Fix: request panel and phone header (`fix: request panel and phone header`)

- A selected request fills the TLDR panel. The head reads `REQUEST · pending` or `REQUEST · rejected`, the request text is in the box, the repository is the only link line, and the History strip has one line, `hh:mm Requested`.
- A question card keeps its own TLDR box while a request fills the panel.
- At phone width the audio button reads `Audio`; its `aria-label` stays `Engage audio`. Measured at 68 x 44, on one line.
- The hive label counts the items and the pending requests (`12 items · 1 request`); rejected requests are not counted.
- TDD: the 4 new page tests failed first, plus the audio label test; then the card TLDR test. `npm test` gives 262 pass, 0 fail.

## Review fix wave (`fix: review findings (page)`)

| Finding | Change | Test |
| --- | --- | --- |
| 1 String `n` | A request-born item has `n: "req-<k>"`; its id is `<repo>-req-<k>` and its label `demo-req-1`. Within a rank, numeric `n` sorts first, then string `n` in natural order (`req-2` before `req-10`). New sample `item-request.json`; `source` (board or hud) is in both item samples and the design table | hud: "request-born items"; page: "shows two request-born items of one repository as two cells" |
| 2 Write access | the ADD tile and a request's Dismiss are disabled without write access | page: "disables the add tile and the request Dismiss without write access" |
| 3 Gates | a selected request shows no gates (`focusedPr` is null) | page: "shows no gates while a request is selected" |
| 4 Dismiss a request | the selection clears (stored as empty) and the focus goes to the ADD tile | page: "clears the selection and focuses the add tile…" |
| 5 Phone word | a pending request reads `PENDING` on the phone, 59px in a 112px cell | page: "names a pending request PENDING on the phone"; measured |
| 6 Audio button | no fixed `aria-label`; the visible text is the name, with `aria-pressed` | page: "toggles the audio label…" |
| 7 Settings write | a plain `set({maxWorkers})` | page: "writes the settings doc with a plain set" |
| 8 History list | `tabindex="0"`, `aria-label="History"`, a `cyan-hover` focus ring | page: "lets the keyboard reach the history list"; measured |
| 9 Request payload | `acceptedAt: null`; `owner/repo#5` is an issue reference; a URL or a reference that names a repository sets the request's repo | hud: requestPayload and requestKind tests |

RED: 12 failures. GREEN: `npm test` gives 272 pass, 0 fail.

## E. Attachments (`feat: attachments on requests and answers`)

- The contract `docs/contracts/0.2.92/assets.d.ts` is copied from the artifact-capabilities skill 0.2.92.
- `src/attachments.js` (with `src/attachments.test.js`) holds the pure parts:
  - `attachmentCheck(file, count)`: the type from the extension (else the clipboard type for a pasted image); png, jpg, jpeg, gif, webp, svg, pdf, txt, md, csv, json; 20 MiB each, 2 MiB for SVG (the contract's cap); not empty; at most 8;
  - `formatSize`;
  - `attachmentRecords(assets, pending)`: uploads in order with `options.type` and keeps `{id, name, contentType, sizeBytes}`, never the url.
- The page asks for `claude.use("assets")`. When it resolves `null`, the Attach controls are hidden: the ADD dialog row and the card row.
- The files come from the "Attach" picker, from paste (`clipboardData.files`) on the description field or the free-answer field, or from a drop onto those fields.
- Pending files show as a strip of thumbnails: an image preview (`URL.createObjectURL`, revoked on remove and after a send), the name cut with an ellipsis, the size, and a × remove button.
- Uploads run only on Add or Send. A failed upload sets the banner "Attachment not uploaded: <reason>" (and the dialog error) and writes nothing. A refused file sets the banner "Attachment not added: <reason>".
- The docs: a request always carries `attachments` (`[]` without files); a free-text answer writes `attachments` with the answer.
- Question cards and a selected request's TLDR panel show the stored attachments. An image is an `<img>` from `/_blob/<id>`; any other file is a link with its name and size. Ids that do not look like asset ids are skipped.
- The fake `assets` (upload and list) is in `test/claude-stub.js` and tested in `test/claude-stub.test.js`. The seed page uses it.
- `attachments: []` is added to `request.json` and `question-text.json`, and the field is in the requests and questions rows of the data model.
- TDD: 25 module and stub tests and 10 page tests failed first. `npm test` gives 293 pass, 0 fail.
- Locally the uploaded images do not display (`/_blob/<id>` 404s on the python server); the published page serves them.

## Attachment edge cases (`fix: attachment edge cases`)

- Drag and drop: `dragover` and `drop` are taken only when the drag carries files, so dragged text still drops into the fields. Measured in Chrome with real `DragEvent`s.
- When an upload fails after earlier files uploaded, `attachmentRecords` deletes those assets (`assets.delete(id)`, errors ignored) before it rejects, so no orphan stays. The fake `assets` gains `delete`.
- An SVG attachment is an `<img>` only, never inside a link.
- Send with files waiting and an empty text sets the banner "Type an answer to send the attachments" and uploads nothing.
- Send is disabled while the card's files upload.
- `item-request.json`: the first history line is "Requested from the HUD 09:46".
- TDD: 6 tests failed first (1 attachments, 5 page), then the fake delete test. `npm test` gives 300 pass, 0 fail.

## ADD tile look (`fix: ADD tile looks like an action`)

- The ADD tile has the `field` fill (no hex fill), a 2px dashed cyan outline drawn by an SVG polygon inside the cell (`stroke-dasharray: 6 5`, `vector-effect: non-scaling-stroke`, so it stays 2px at 112 x 97 on the phone), and a large thin plus (SVG, 34px, 1.2 stroke) above `ADD` in cyan mono.
- Hover and keyboard focus fill the tile with the new token `cyan-tint` (`#0e2a36`). On focus the outline turns solid `cyan-hover`. Without write access the tile is muted with a slate outline.
- Contrast: cyan on `field` 11.97:1, cyan on `cyan-tint` 8.98:1.
- The pending request cells keep the muted style.
- TDD: the markup test failed first. `npm test` gives 301 pass, 0 fail.

## Settings stepper (`fix: settings stepper`)

- "Agents working at once" is a grouped stepper: a `−` button, the value (a read-only `role="spinbutton"` input with `aria-valuemin` 1, `aria-valuemax` 4 and `aria-valuenow`, mono digits, still the labelled control, focused when the dialog opens), and a `+` button. All three sit in one 44px group with a 1px `line` border and square corners.
- `−` is disabled at 1 and `+` at 4. When the pressed button turns disabled, the focus moves to the value. ArrowUp and ArrowDown on the value step it too.
- `steppedMaxWorkers(value, step)` in hud.js keeps the value from 1 to 4. Save is unchanged.
- TDD: the 3 stepper tests failed first; the focus test was added with its fix. `npm test` gives 306 pass, 0 fail.

## ADD dialog infers the repository (`fix: ADD dialog infers the repository`)

- I removed the Repository field and its local-storage key.
- A muted 14px help line under the text field (also its `aria-describedby`) reads: "Paste an issue link, or describe the work with enough context: which app or repository, what to change, and why."
- `requestPayload({text, now})` writes `repo` only when the text names one (an issue URL or `owner/repo#n`), else `repo: null`; Jarvis infers it.
- The request panels show the repository line only when a repository is set.
- The design table row is updated. The seed's rejected request reads `acme/other#77`.
- TDD: 11 tests failed first. `npm test` gives 307 pass, 0 fail.

## Status and controls in the top-right panel (`fix: status and controls in the top-right panel`)

- The "SELECTED · …" box under the hive is gone on desktop and phone (`panelMarkup`, `requestPanelMarkup`, the `panel-slot` markup and the `.panel*` and `.chase` styles are deleted).
- The TLDR panel has a status line right under its head: the cell word and the item `next` (e.g. `QUESTION · waits for a human approval on the head`) in the cell tone (`.tldr-status`, mono 13px, 14px on the phone).
- A request reads `PENDING · waits for Jarvis` or `REJECTED · <note>`.
- The item controls move to `.tldr-actions` under History: Retry and Skip for a blocked or failed item, Chase now with `waits for business hours` outside business hours, and Dismiss for a rejected request. On the phone they form a 2-column grid with the chase note on a full row.
- The gates row keeps only its label and the pips.
- The hive takes the column height on desktop. `hiveBoxHeight(available)` gives whole rows plus a 36px edge, so the box edge crosses no cell text. A `ResizeObserver` measures the column. At 1440x900 the box is 686px (5 rows); at 1440x720 it is 556px (4 rows), and the page still fits.
- TDD: 8 page tests failed first (moved to the panel), then the business-hours test and the `hiveBoxHeight` tests. `npm test` gives 311 pass, 0 fail.

## Canvas values and design-rule findings (`fix: design-rule findings`)

The canvas values arrived after the ADD tile and stepper commits, so they are in this commit:

- ADD tile: dash `6 4`; plus 32px (24px on the phone) with a 1.5px non-scaling stroke; `cyan-tint` is now `#0d2a3a` (cyan on it 8.94:1).
- Stepper: grid `44px 1fr 44px` (160px wide), value mono 16px.

The design-rule findings:

| Finding | Change |
| --- | --- |
| The thumbnail remove button is 36px | 44 x 44 |
| The hive cuts its last row through the text | fixed in the panel commit: `hiveBoxHeight` ends 36px into the next row, inside the cells' text-free edge (measured: no text crossed) |
| The selected panel repeats the title | the selected box is gone (panel commit); the TLDR panel shows the title once |
| The hive label ends in "one cell each" | dropped: `Hive · 12 items · 1 request` |

TDD: 3 tests failed first (label, ADD look), then the 2 older label tests. `npm test` gives 311 pass, 0 fail.

## Collapsible history and Chase now in the header (`fix: collapsible history; Chase now in the header`)

- History:
  - The head row has a toggle at its right: a 44 x 44 transparent button that holds a 24 x 24 bordered box with mono `−` (open) or `+` (collapsed). The button carries `aria-expanded` and `aria-controls` (the list).
  - Collapsed, `.history[data-collapsed]` hides the list and the head reads `History · last hh:mm`.
  - The state is stored as `jarvisHud.historyCollapsed` inside try/catch. Request panels use the same box.
- Chase now:
  - The button moves out of the panel foot to the `chase` grid area between Engage audio and Stop run. On the phone it is a full-width row above Stop.
  - It acts on the selected item. It is disabled, with the reason in its title, when no item is selected (or a request is selected), when the item has no PR, without write access, while a chase is queued (label `Chase queued`), or outside business hours. In the last case the note `waits for business hours` shows beside it (`aria-describedby`).
  - The panel foot keeps Retry, Skip and a request's Dismiss.
- TDD: 7 page tests failed first (5 Chase cases including the command write for the selected item, 2 history cases), plus the history focus test. `npm test` gives 315 pass, 0 fail.
- The page still fits the viewport at 1440x900, 1440x720 and 1200x720.

## Concerns

- None open after the fix commit.
