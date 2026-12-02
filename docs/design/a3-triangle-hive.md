# A3 Triangle Hive: build spec

Source: the canvas https://claude.ai/artifact/WJtW3ELRQ1gYMrRrfW3ke6. Its boards link `project/hud.css`, a copy of `src/hud.css`, and use the markup `src/page.js` writes.

| Board                                                | Shows                                                                                         |
| ---------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `Main.dc.html`                                       | desktop 1440 × 900, waiting, question cell selected                                           |
| `v3-phone.dc.html`                                   | phone 390, the same data, full scroll                                                         |
| `desktop-states.dc.html`                             | reactor and header in booting, working, waiting, stopped, offline                             |
| `desktop-parts.dc.html`                              | TLDR panel (item, request), card states, rows, selected panels, pending controls, cell states |
| `desktop-add.dc.html`, `phone-add.dc.html`           | Add dialog open, with attachments                                                             |
| `desktop-settings.dc.html`, `phone-settings.dc.html` | Settings dialog open                                                                          |
| `v3-card.dc.html`                                    | mechanisms and findings                                                                       |

Data model and question flow: `2026-10-28-jarvis-hud-design.md`.
Sample data on the boards: run `waiting`, Iteration 3, last wake 10:30, next wake 10:32, 01:38 left.

Two parts are canvas proposals from user comments (2026-10-28) and are not in `src/hud.css` yet: the ADD tile look and the stepper in Settings. Both are below, marked **proposal**.

## Tokens

### Colour

| Token        | Hex                    | Use                                                            |
| ------------ | ---------------------- | -------------------------------------------------------------- |
| `field`      | `#05090F`              | Page background, input background, countdown text on the core  |
| `panel`      | `#0B1622`              | Raised surfaces                                                |
| `line`       | `#1E3A52`              | Borders, housing outline                                       |
| `text`       | `#DCEAF5`              | Body text                                                      |
| `muted`      | `#8FA6BA`              | Labels, secondary text, todo cells                             |
| `cyan`       | `#4FD8FF`              | Accent, buttons, working and review state, links               |
| `cyan-hover` | `#9BE8FF`              | Link hover                                                     |
| `cyan-dim`   | `#2A8FB0`              | Tick ring, working segment of the count ring                   |
| `slate`      | `#3A5266`              | Todo segment of the count ring                                 |
| `gold`       | `#F2B84B`              | Open question: triangle, card border, recommended option       |
| `red`        | `#FF5A66`              | Blocked, a gate Jarvis must fix (ring arc), Stop               |
| `green`      | `#5BE39A`              | Merged / done                                                  |
| `gold-tint`  | `#17130A`              | Question card and question cell background                     |
| `red-tint`   | `#1A0D12`              | Blocked cell and blocked panel background                      |
| `hex`        | `#0C1C2A`              | Default hex cell background                                    |
| `housing`    | `#070D15`              | Reactor housing fill                                           |
| `core-shell` | `#0A1A26`              | Outer triangle fill                                            |
| `core-hot`   | `#DFF8FF`              | Inner triangle (white-hot core)                                |
| `scrim`      | `rgba(5, 9, 15, 0.72)` | Dialog backdrop                                                |
| `cyan-tint`  | `#0D2A3A`              | Permission card background; **proposal**: ADD tile and stepper button hover and focus fill |

Light OS theme: the page stays dark (`color-scheme: dark`). The dark values repeat under `prefers-color-scheme: dark` and `[data-theme="dark"]`; there are no light tokens.

### Type

Google Fonts URL (one link):

```
https://fonts.googleapis.com/css2?family=Chakra+Petch:wght@400;500;600&family=Orbitron:wght@500;700&family=Share+Tech+Mono&display=swap
```

| Role              | Family                                          | Size desktop | Size phone  | Other                                               |
| ----------------- | ----------------------------------------------- | ------------ | ----------- | --------------------------------------------------- |
| Body              | Chakra Petch 400                                | 15px / 1.45  | 15px / 1.45 |                                                     |
| Question title    | Chakra Petch 600                                | 20px         | 18px        |                                                     |
| Wordmark `JARVIS` | Orbitron 700                                    | 22px         | 15px        | letter-spacing .12em, cyan                          |
| Run state         | Orbitron 500                                    | 15px         | 13px        | letter-spacing .12em                                |
| Label             | Share Tech Mono                                 | 13px         | 14px        | uppercase, letter-spacing .12em (.1em phone), muted |
| Data, ids, gates  | Share Tech Mono                                 | 13–14px      | 14px        |                                                     |
| Countdown in core | Share Tech Mono                                 | 30px         | 17px        | `field` colour                                      |
| Hex cell text     | Chakra Petch (desktop), Share Tech Mono (phone) | 13px / 1.25  | 14px / 1.2  |                                                     |

Minimum text on the phone: 14px.

### Spacing, radii, sizes

- Spacing values in use: 2, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32 px.
- Radii: 0 for every box and button. Shapes come from SVG circles, triangles and the hex `clip-path`.
- Touch target: min 44px height for every button; option buttons min 48px.
- Button: mono 14px uppercase, letter-spacing .06em, padding 0 14px (12px phone), 1px border, radius 0. Hover: `cyan-hover` border and text. Disabled: `line` border, `muted` text, `not-allowed`.
- Focus: 2px `cyan-hover` outline, offset 2px (−2px inside rows and steppers).
- Scroll areas (hive, cards, history): `scrollbar-width: thin`, `line` on `field`.

## Layout at 1440

Root: 1440 wide, padding 20px 32px, column, gap 16px.
At 1200px and wider the page is exactly the viewport height (no page scroll); the main grid takes the height left under the header.

| Order | Region          | Size                                                          | Content                                                                                                                                                                                                                                                                                                                                                |
| ----- | --------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1     | Header          | grid areas `head controls stop settings`, 44px                | `JARVIS`, run state (gold when a question is open), `Iteration 3 · last wake 10:30` (`No run yet` without a run), spacer, Engage audio; then Chase now and Wake Jarvis now (`.controls`, gap 16, see Header controls and popover); then Stop run; then the Settings cog (44 × 44, 22px gear) |
| 1a    | Banner          | full width, only with text                                    | `red-tint`, 1px `red`: a failure, `Jarvis did not wake at hh:mm; last data hh:mm`, or `You can see this run, but you cannot change it`                                                                                                                                                                                                                 |
| 2     | Main grid       | `grid-template-columns: 380px minmax(0,1fr) 460px; gap: 28px` | three columns below                                                                                                                                                                                                                                                                                                                                    |
| 2a    | Hive column     | 380px                                                         | label `Hive · 12 items · 1 request · one cell each` (request count only when one is pending); hive box 380 wide; today at most 590 high with the selected panel under it; **proposal**: the box fills the column from under the label to the page padding (`flex: 1 1 auto`, about 769px at 1440 × 900, so 15 cells fit) and scrolls inside after that |
| 2b    | Core column     | about 480px                                                   | reactor at most 480 × 480 (margin-top 20), smaller when the column is narrower or the viewport lower; count line; gate strip (ring and whose move, 440 × 132; see Gates)                                                                                                                                                                                 |
| 2c    | Question column | 460px, full height                                            | TLDR panel of the selected item on top; the question cards below in an area that scrolls (thin scrollbar, `line` on `field`)                                                                                                                                                                                                                           |

Hive cell positions (cell 150 × 130, column step 113px, odd columns down 65px):

| Column | x   | y values          |
| ------ | --- | ----------------- |
| 0      | 0   | 0, 130, 260, 390  |
| 1      | 113 | 65, 195, 325, 455 |
| 2      | 226 | 0, 130, 260, 390  |

Cell order: first the ADD tile, then the requests (`request` inbox docs not accepted, oldest first), then the items by actionability (`actionabilityRank` in `src/hud.js`): 1 open question or permission prompt, 2 attach question, 3 waits on the user (a blocked or failed worker, changes requested without a worker, or a chase possible now: in review, PR, no worker, not chased, no pending chase command, business hours), 4 worker working, 5 in review on others, 6 todo, chained, resume, umbrella, 7 blocked or unknown class, 8 skipped, 9 merged; ties by issue number. No gate is the user's. Positions fill row by row from the top left (`hivePositions`), as many columns as fit the box (3 at 1440 and at 390). On the phone the `TODO ×n` fold comes before `MERGED ×n`.
More than 12 items: the hive box scrolls vertically.

## Layout at 390

Root: 390 wide, padding 16px, column, gap 12px.

| Order | Region              | Size                                           | Content                                                                                |
| ----- | ------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------- |
| 1     | Header              | 44px                                           | `JARVIS`, run state, spacer, `Audio` (68 × 44, one line), Settings cog                 |
| 1b    | Header controls     | full width, 44px, 2 columns, gap 8             | Chase now; Wake Jarvis (`Wake Jarvis` + count) when something waits, else Chase alone  |
| 2     | Reactor             | 260 × 260, centred                             | same SVG, scaled from viewBox 480; countdown 17px at y 120                             |
| 3     | Count line          | 1 line, wraps                                  | `4 merged · 2 review · 2 working · 3 todo · 1 blocked`                                 |
| 4     | TLDR panel          | full width                                     | the selected item, as on desktop                                                       |
| 4a    | Question card       | full width                                     | same parts as desktop, options stacked                                                 |
| 5     | Label `Hive`        |                                                |                                                                                        |
| 6     | Hive                | sized to its cells, 280 wide, centred          | every cell but a shut fold's, 112 × 97, row by row; columns x 0 / 84 / 168; column 1 down 48px; y step 97 |
| 7     | Selected-cell panel | full width                                     | blocked item with Retry and Skip (2-column grid)                                       |
| 8     | Gates line          | 1 line                                         | mini ring (30px) and `#120 · reviewer-a approves the head`, the subject in the owner tone  |
| 9     | Stop                | full width, 44px                               | `Stop run after this wake`                                                             |

The phone keeps no row for the controls at the bottom any more: Chase now and Wake Jarvis sit in row 1b, under the header, so both are in view when the page opens.

Phone hive rule (Remote Part B Task 8, which replaced "at most 8 cells": the phone is a client of its own, and the cap hid Items with no way to reach them): the ADD tile, every request, every item but the TODO and MERGED ones, then the folds. TODO and MERGED items fold into one cell each (`TODO ×n` before `MERGED ×n`), and a fold is a toggle (`aria-expanded`, its third line `show` or `hide`): open, its cells follow it, and the fold and its cells share a ring in its word's tone (`HexCell` `group`). The page follows the phone's order (`hiveLayout`'s `phoneOrder`), so the tab order is the order on the screen. A tap on a cell scrolls its panel, above the cards, into view and focuses it. Cell text: state word (`ASK` for a question, `PENDING` for a request) and the issue number only.
Under 1200px the page is one column, max-width 720px, padding 16px; the TLDR panel and all cards come before the hive.
Width budget: 358px content; hive 280px; reactor 260px.


### An umbrella's territory (issue #45), the flower (issue #63)

Source: the canvas "Umbrella rendering" (issue #45's U1 "Territory", artboard Main), replaced by issue #63's proposal 5, "Flower" (board P5-Flower, the maintainer's pick of 2026-12-02): U1's tab took a row of its own, so the rows after it no longer interlocked. An umbrella Item whose children are cells of the same view is the epic cell at the heart of its children, on one ground, in a normal hex slot of the one lattice.

- **Which children** (`ui/src/model/territory.ts`, `groupHive`): a cell's umbrellas are the epic of its `epic` batch, then its issue's parent (the engine's `Item.parent`, protocol 20); it sits under the first that is an `umbrella` cell of the hive's view (after the batch chip's filter), never itself. An umbrella with a child leads a territory and is no child of another; one with no child in view keeps its single UMBRELLA cell.
- **Order**: the cluster (the epic and its children) ranks at its most urgent child, and its children keep their own order; every other cell keeps the actionability order. The page's order is the epic, then its children, at the cluster's rank.
- **Layout** (`ui/src/model/flower.ts`, `flowerSlots`; `geometry.ts`'s `hiveLayout` turns slots into px, on a desktop and a phone alike): the lattice is flat-top hexes, every odd column half a cell lower, as many rows as the cells need and no more. A cluster's epic takes the slot (from the first free one to two rows on) that leaves, in this order of weight, no hole the later cells cannot fill, its children nearest it (the fewest rings), its six neighbours inside the column count, and the earliest place. Its children take the epic's free neighbours below it first, then those above it, each ring in reading order (a seventh child and more the next ring out, so the cluster stays one piece); where that would leave a hole no later cell fills, the nearest free slots in reading order. Every other cell fills the free slots in order. On one or two columns the epic takes its rank and its children the next free slots. No tab, no band, no extra row.
- **The epic cell** (`HexCell` `kind="epic"`, `.cell-epic`): the territory's ground (`--color-territory-ground`, slate-deep) for its fill, its edge (`--color-territory-edge`, the muted colour) as its 2px ring, an inner ring at 80% of the tile (1.2px), at 0.92 in its tile as its children are; its words `EPIC · #<n>`, the title cut after two lines, and `<closed>/<children> CLOSED` (a phone: `EPIC`, the number, `<closed>/<children>`). Its hex is `hex-<epic id>`, a button named `Epic #<n>, <closed> of <children> closed, <id>, <title>`; a press selects the epic, as any cell's does.
- **Ground** (`Territory.Ground`): a hex per member (the epic and its children), 1.04 times its tile, in the territory's ground, so neighbours merge; no edge. The children's cells sit at 0.92 in their tiles (`HexCell` `ground="territory"`), so the ground shows round each of them. The edge colour keeps 3:1 to the ground and the hive.
- **Counts** (`Territory.Counts`): under the hive, one line per territory, `E40 · ● 2 of 6 merged · ● 1 asks you · ● 1 blocked · 1 task open`: merged always, the others only above 0; a coloured count (merged green, asks you gold, blocked red) has its dot, `task(s) open` (the waiting children) is muted with none. The line is a button that opens the epic's panel too, 44px tall on a phone.
- **Phone**: the same flower; the territory is no fold. Its children never go into the TODO or MERGED folds.
- **State system**: the ground and the epic cell never move (the epic acts on nothing); the breathe and the orbit stay on the child that needs the user or that Jarvis works. Every count is a word. Reduced motion stops every loop, as before.

## Reactor

SVG, viewBox `0 0 480 480`, centre (240, 240). Layers, outside in:

| Layer         | Geometry                                                                               | Data                                          |
| ------------- | -------------------------------------------------------------------------------------- | --------------------------------------------- |
| Housing       | circle r 236, fill `housing`, stroke `line`                                            | none                                          |
| Tick ring     | circle r 232, stroke `cyan-dim` 6, dasharray `1 11`                                    | none (decoration of the housing)              |
| Count ring    | circle r 214, stroke 12 (16 on phone), start at 12 o'clock                             | one arc per class, length ∝ count, 8–12px gap |
| Gold triangle | points `240,44 409.7,338 70.3,338`, stroke `gold` 3                                    | present only while a question is open         |
| Core shell    | triangle `240,70 387.2,325 92.8,325`, fill `core-shell`, stroke `cyan` 2, glow filter  | none                                          |
| Coil          | triangle `240,100 361.2,310 118.8,310`, stroke `cyan` 14, dasharray `16 6`, opacity .7 | none                                          |
| Hot core      | triangle `240,135 331,292.5 149,292.5`, fill `core-hot`, glow filter                   | holds the countdown                           |
| Countdown     | HTML over the SVG, centred on the centroid (240, 240)                                  | `mm:ss` to `nextWake`, then `TO hh:mm` 11px   |

Count ring arc lengths. Circumference at r 214 = 1344.6; per item = 1344.6 / total. Order and colours: merged `green`, in review `cyan`, working `cyan-dim`, todo `slate`, blocked `red`. Each arc = n × per-item − gap; dashoffset = −(sum of the previous arcs at full length).

Reactor states:

| State            | Trigger (db)                                            | Visual                                                                                                                                  |
| ---------------- | ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| At rest          | `run.state` working, no open question                   | count ring, cyan core, no gold triangle; countdown in `field` on the core                                                               |
| Question waiting | any question in `hud/state` without an answer or dismiss in the inbox                   | gold triangle turns and breathes; header state `WAITING` in gold; card shown                                                            |
| On a wake        | `run.lastWake` changes                                  | core triangle steps 120° in 600ms; count ring arcs animate to the new lengths                                                           |
| Booting          | `run.state` booting                                     | count ring empty; core at opacity .5; countdown text `BOOT`                                                                             |
| Stopped          | `run.state` stopped                                     | no tick ring motion, core fill `line`, countdown text `STOPPED`; Stop hidden                                                            |
| Offline          | `claude.use("db")` resolves null, or `onSnapshot` error | all strokes `slate`, core fill `line`, countdown replaced by `OFFLINE` and `last data hh:mm`; commands disabled with the reason as text |

Reactor CSS and markup, as in `src/hud.css` and `src/index.html` (the boards link the same file):

```css
.reactor {
  position: relative;
  container-type: inline-size;
  width: min(480px, 100%);
  aspect-ratio: 1;
  margin-top: 20px;
}

.reactor svg {
  display: block;
  width: 100%;
  height: 100%;
}

.housing {
  fill: var(--housing);
  stroke: var(--line);
}

.ticks {
  fill: none;
  stroke: var(--cyan-dim);
  transform-box: view-box;
  transform-origin: 240px 240px;
  animation: spin 90s linear infinite reverse;
}

.hud:is([data-state="stopped"], [data-state="offline"]) .ticks {
  animation: none;
}

.arcs {
  stroke-width: 12;
}

.arc-merged {
  stroke: var(--green);
}

.arc-review {
  stroke: var(--cyan);
}

.arc-working {
  stroke: var(--cyan-dim);
}

.arc-todo {
  stroke: var(--slate);
}

.arc-blocked {
  stroke: var(--red);
}

.gold-tri {
  stroke: var(--gold);
}

.hud:not([data-question="open"]) .tri {
  display: none;
}

.shell {
  fill: var(--core-shell);
  stroke: var(--cyan);
}

.coil {
  stroke: var(--cyan);
}

.hot {
  fill: var(--core-hot);
}

.shell,
.coil,
.hot {
  transition:
    opacity 400ms ease-out,
    fill 400ms ease-out,
    stroke 400ms ease-out;
}

.hud[data-state="booting"] :is(.shell, .coil, .hot) {
  opacity: 0.5;
}

.hud[data-state="stopped"] .hot,
.hud[data-state="offline"] .hot {
  fill: var(--line);
}

.hud[data-state="offline"]
  .reactor
  :is(.housing, .ticks, .arc, .gold-tri, .shell, .coil) {
  stroke: var(--slate);
}

.core-text {
  position: absolute;
  left: 0;
  right: 0;
  top: 45.42%;
  display: flex;
  flex-direction: column;
  align-items: center;
  color: var(--field);
}

.hud[data-state="stopped"] .core-text,
.hud[data-state="offline"] .core-text {
  color: var(--text);
}

.countdown {
  font-size: clamp(17px, 6.25cqi, 30px);
  line-height: 1;
  font-variant-numeric: tabular-nums;
}

.countdown-to {
  font-size: 11px;
  letter-spacing: 0.12em;
}

.offline {
  display: flex;
  flex-direction: column;
  align-items: center;
  font-size: clamp(14px, 3.4cqi, 17px);
  letter-spacing: 0.12em;
}
```

The `.tri`, `.br`, `.arc`, `.core` motion rules and their reduced-motion block are in the Motion section of `src/hud.css`.

```html
<div class="reactor">
  <svg viewBox="0 0 480 480" aria-hidden="true">
    <defs>
      <filter id="g3" x="-50%" y="-50%" width="200%" height="200%">
        <feGaussianBlur stdDeviation="7" result="b"></feGaussianBlur>
        <feMerge>
          <feMergeNode in="b"></feMergeNode>
          <feMergeNode in="SourceGraphic"></feMergeNode>
        </feMerge>
      </filter>
    </defs>
    <circle class="housing" cx="240" cy="240" r="236"></circle>
    <circle
      class="ticks"
      cx="240"
      cy="240"
      r="232"
      stroke-width="6"
      stroke-dasharray="1 11"
    ></circle>
    <g class="arcs" transform="rotate(-90 240 240)" fill="none">
      <circle
        class="arc arc-merged"
        cx="240"
        cy="240"
        r="214"
        style="stroke-dasharray: 438.2 2000; stroke-dashoffset: 0"
      ></circle>
      <circle
        class="arc arc-review"
        cx="240"
        cy="240"
        r="214"
        style="stroke-dasharray: 214.1 2000; stroke-dashoffset: -448.2"
      ></circle>
      <circle
        class="arc arc-working"
        cx="240"
        cy="240"
        r="214"
        style="stroke-dasharray: 214.1 2000; stroke-dashoffset: -672.3"
      ></circle>
      <circle
        class="arc arc-todo"
        cx="240"
        cy="240"
        r="214"
        style="stroke-dasharray: 326.1 2000; stroke-dashoffset: -896.4"
      ></circle>
      <circle
        class="arc arc-blocked"
        cx="240"
        cy="240"
        r="214"
        style="stroke-dasharray: 102.0 2000; stroke-dashoffset: -1232.5"
      ></circle>
    </g>
    <g class="tri">
      <polygon
        class="br gold-tri"
        points="240,44 409.7,338 70.3,338"
        fill="none"
        stroke-width="3"
      ></polygon>
    </g>
    <g class="core">
      <polygon
        class="shell"
        points="240,70 387.2,325 92.8,325"
        stroke-width="2"
        filter="url(#g3)"
      ></polygon>
      <polygon
        class="coil"
        points="240,100 361.2,310 118.8,310"
        fill="none"
        stroke-width="14"
        stroke-dasharray="16 6"
        opacity=".7"
      ></polygon>
      <polygon
        class="hot"
        points="240,135 331,292.5 149,292.5"
        filter="url(#g3)"
      ></polygon>
    </g>
  </svg>
  <div class="core-text">
    <span class="countdown m">01:38</span>
    <span class="countdown-to m">TO 10:32</span>
    <span class="offline m" hidden>OFFLINE</span>
  </div>
</div>
```

Arc values above are for 4 merged, 2 review, 2 working, 3 todo, 1 blocked (`arcStyles` in `src/page.js`, gap 10).

Note: the 11px `TO hh:mm` sits on `core-hot` at 18.06:1. On the phone it is left out (14px minimum).

## Hex cell

CSS, as in `src/hud.css` (desktop size; phone overrides: 112 × 97, padding 0, Share Tech Mono 14px / 1.2):

```css
.hx {
  position: absolute;
  width: 150px;
  height: 130px;
  clip-path: polygon(25% 0, 75% 0, 100% 50%, 75% 100%, 25% 100%, 0 50%);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  gap: 2px;
  padding: 0 26px;
  box-sizing: border-box;
  border: 0;
  cursor: pointer;
  font-family: "Chakra Petch", sans-serif;
  font-size: 13px;
  line-height: 1.25;
  color: var(--text);
  background: var(--hex);
}
.ring {
  position: absolute;
  width: 150px;
  height: 130px;
  clip-path: polygon(25% 0, 75% 0, 100% 50%, 75% 100%, 25% 100%, 0 50%);
  pointer-events: none;
  background: transparent;
}
```

Outlined cell (question, blocked, selected): a `.ring` behind the cell in the outline colour, and the `.hx` on top with `transform: scale(.96)`, so 2–3px of the ring shows as the border.

```html
<div class="ring" style="left:0;top:0;background:#FF5A66"></div>
<button
  class="hx"
  type="button"
  style="left:0;top:0;transform:scale(.96);background:#1A0D12"
>
  <span class="m" style="color:#FF5A66">BLOCKED</span><span>components-212</span
  ><span style="color:#FF5A66">selected</span>
</button>
```

The cell is a `<button>`. Its accessible name: class, repo-n and title (`aria-label`), because the visible text is short.

Cell content: line 1 the state word (mono), line 2 the repo-n or PR number, line 3 optional (a review cell's mini ring and owner, or `selected`).

### Per item class

| Class                     | Background  | State word colour         | Outline     | State word                                                                |
| ------------------------- | ----------- | ------------------------- | ----------- | ------------------------------------------------------------------------- |
| Question open (any class) | `gold-tint` | `gold`                    | `gold` ring | `QUESTION` (`ASK` on phone)                                               |
| BLOCKED                   | `red-tint`  | `red`                     | `red` ring  | `BLOCKED`                                                                 |
| In review                 | `hex`       | `cyan`                    | none        | `REVIEW` + `#pr`; line 3 a 26px mini ring and `on reviewer-a` in the owner tone |
| Resume                    | `hex`       | `cyan`                    | none        | `RESUME`                                                                  |
| Todo                      | `hex`       | `muted` (whole cell text) | none        | `TODO`                                                                    |
| Chained                   | `hex`       | `muted`                   | none        | `CHAINED`                                                                 |
| Umbrella                  | `hex`       | `muted`                   | none        | `UMBRELLA` (with a child in view: no cell, its territory's tab instead)   |
| Done                      | `hex`       | `green`                   | none        | `MERGED` + `#pr`                                                          |
| Skipped                   | `hex`       | `muted`                   | none        | `SKIPPED`                                                                 |

### Per worker state (overrides the class colour while a worker exists)

| `worker.state` | State word | Colour                      | Line 2      |
| -------------- | ---------- | --------------------------- | ----------- |
| working        | `WORKING`  | `cyan`                      | `n · :port` |
| blocked        | `BLOCKED`  | `red`, `red-tint`, red ring | repo-n      |
| failed         | `FAILED`   | `red`, `red-tint`, red ring | repo-n      |
| done           | class word | class colour                |             |

Selected cell (issue #34): its state's ring stays, and it takes the hover's lift whether a pointer is over it or not, on a phone too: a glow around the cell (`drop-shadow` 10px of its ink at 45%) and `accent` 10% in its fill. Outside the ring, a 3px line in `--color-cell-selection` (`focus`, `cyan-hover`) on a 6px keyline in `--color-cell-selection-keyline` (`field`), both scaled 1.1, so the keyline clears the cell's own ring; wider than any ring (2.4px at most) and than focus's and a press's 2px outline (scaled 1.05), which shows inside it. The keyline keeps the line 3:1 beside a neighbour's ring: the line reads 14.6:1 on it, the keyline 6.6:1 to red, 11.2 to gold and 12.3 to green (`cyan-hover` beside them reads 2.2, 1.3 and 1.2). The cell rises over a hovered or pressed neighbour, whose hex would cover its line. A hovered cell lifts the same way but draws no line. Line 3 `selected`; its detail shows in the selected-cell panel.
Focus: the clip-path cuts a normal outline. Draw the focus ring inside: on `:focus-visible` show the `.ring` in `cyan-hover` and scale the cell to .92.

### Request cells

A request (a `request` inbox doc, pending or rejected) is a cell after the ADD tile. Pending: `muted` tone, word `ADD · pending` (`PENDING` on the phone), line 2 `Requested hh:mm`. Rejected: `red` tone, `red-tint`, red ring, word `REJECTED`. A selected request, pending or rejected, wears the selected cell's look (the lift and the 3px line on its keyline) and line 3 `selected`.

### ADD tile (proposal)

The first cell. It is an action, not a status, so it has no fill and no ring (user comment 2026-10-28). Today `src/hud.css` draws a muted `+ ADD` cell with the cyan ring on hover; the canvas proposal replaces it:

- a dashed 2px `cyan` hex outline on `field` (an SVG polygon over the cell, `vector-effect: non-scaling-stroke`, so it scales to 112 × 97);
- a thin plus, 32px (24px on the phone), stroke 1.5px `cyan`;
- the label `ADD` in `cyan` mono (13px, 14px on the phone): 11.97:1 on `field`, 8.94:1 on `cyan-tint`;
- hover and focus: fill `cyan-tint`; focus also turns the outline solid `cyan-hover`; disabled (no db, view only): `slate` outline and plus, `muted` label.

```css
:root {
  --cyan-tint: #0d2a3a;
}
.add-tile .ring {
  display: none;
}
.add-tile .hx {
  background: var(--field);
  color: var(--cyan);
  gap: 4px;
}
.add-frame {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  fill: none;
  stroke: var(--cyan);
  stroke-width: 2;
  stroke-dasharray: 6 4;
  vector-effect: non-scaling-stroke;
  pointer-events: none;
}
.add-plus {
  width: 32px;
  height: 32px;
  fill: none;
  stroke: var(--cyan);
  stroke-width: 1.5;
  stroke-linecap: square;
}
.add-tile .word {
  color: var(--cyan);
}
.add-tile:hover .hx,
.add-tile .hx:focus-visible {
  background: var(--cyan-tint);
  color: var(--cyan);
  transform: none;
}
.add-tile:has(.hx:focus-visible) .add-frame {
  stroke: var(--cyan-hover);
  stroke-dasharray: none;
}
.add-tile .hx:disabled {
  cursor: not-allowed;
}
.add-tile .hx:disabled :is(.add-frame, .add-plus) {
  stroke: var(--slate);
}
.add-tile .hx:disabled .word {
  color: var(--muted);
}
@media (max-width: 1199px) {
  .add-plus {
    width: 24px;
    height: 24px;
  }
}
```

```html
<button
  class="hx"
  type="button"
  aria-haspopup="dialog"
  aria-label="Add an issue or a task for Jarvis"
>
  <svg
    class="add-frame"
    viewBox="0 0 150 130"
    preserveAspectRatio="none"
    aria-hidden="true"
  >
    <polygon points="38,1 112,1 149,65 112,129 38,129 1,65"></polygon>
  </svg>
  <svg class="add-plus" viewBox="0 0 32 32" aria-hidden="true">
    <path d="M16 3v26M3 16h26"></path>
  </svg>
  <span class="m word">ADD</span>
</button>
```

## TLDR panel

The TLDR box style (the name is internal: the page shows and announces no `TLDR` word; the panel's `aria-label` is the item type, `Issue` without one), with label `TYPE · repo-n` (the item `type` in upper case, `ISSUE` without one, e.g. `BUG · frontend-5019`), the item title (600, 17px), the `tldr` text, the links row, and a History strip: the last 8 `history` lines as `hh:mm line` in mono 13px, the newest at the bottom, scrolling inside the panel at 1200px and wider (at most 8.5em).
Under the links: the attachments (`attachments[]`): an image as a 72 × 72 thumbnail with a 1px `line` border, any other file as a link with its size in muted mono. All link to `/_blob/<id>`.
Item: the selected cell; else the first item with an open question; else the first item; no panel without items. The question column shows only the selected item's questions and those of no item on the board (the run's own, a request's "which repository?"); one line under them, `Open questions on`, names each other item with open questions as a button that selects it (`questionsFor` in `src/hud.js`). The delay line still counts every open question.
Request selected: the same box with label `REQUEST · pending` (or `rejected`), the request text, its attachments, the repository link, and History `hh:mm Requested`.

## Question card

Background `gold-tint`, 1px `gold` border, padding 20 (14 phone), column, gap 12 (10 phone).

| Order | Part            | Detail                                                                                                                                                                                                                                                    |
| ----- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | Label row       | `Question · frontend-5019` in gold; right: `asked 10:14` muted                                                                                                                                                                                            |
| 2     | Title           | `question` text, Chakra Petch 600, 20px (18 phone)                                                                                                                                                                                                        |
| 3     | TLDR box        | only when the question's item is not the item in the TLDR panel; `field` background, 1px `line` border, padding 12; label `TYPE` (the item type in upper case, `ISSUE` without one; no `TLDR` word); `tldr` 14px (15 phone); links row from `links[]`, gap 16, wraps |
| 4     | Options A, B, … | `.opt` buttons from `options` (2 to 5); the `recommended` one has a `gold` border, gold letter and `RECOMMENDED` in mono 13px                                                                                                                             |
| 5     | Evidence        | `evidence`, 14px, muted                                                                                                                                                                                                                                   |
| 6     | Free answer     | input (`field` background, min-height 44, 15px, 16px on phone) + `Send` (`.btn.solid`); visually hidden label `Free answer`                                                                                                                               |
| 7     | Delay line      | gold 14px: `Your answer wakes Jarvis.` on the last open question, else `Jarvis reads your answer when you answer the last open question, or at hh:mm.` (`your Dismiss` on an attach card; `at the next wake, hh:mm.` when the page cannot wake Jarvis)                                                                                                                                                                   |

```css
.opt {
  display: flex;
  gap: 12px;
  align-items: baseline;
  text-align: left;
  width: 100%;
  min-height: 48px;
  padding: 10px 14px;
  background: #05090f;
  color: #dceaf5;
  border: 1px solid #1e3a52;
  font-family: "Chakra Petch", sans-serif;
  font-size: 15px;
  cursor: pointer;
}
.opt.rec {
  border-color: #f2b84b;
}
```

States:

| State                                                      | Visual                                                                                                          |
| ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Open                                                       | as above                                                                                                        |
| Answer sent, not yet read                                  | options disabled; chosen option keeps a cyan border; delay line becomes `Sent hh:mm. Jarvis reads it at hh:mm.` |
| Answered from the terminal (`source: terminal`)            | card closes; one log line `answered in the terminal`                                                            |
| Read by Jarvis (`status: answered` and a later `lastWake`) | card leaves; gold triangle stops when no question is open                                                       |
| Several open                                               | label shows `Question 1 of N`; next one comes after an answer                                                   |

Card kinds (`questions.kind`):

| Kind    | Body between title and delay line                                                                                |
| ------- | ---------------------------------------------------------------------------------------------------------------- |
| choice  | options (2 to 5) with the recommended one marked, evidence, free answer with the paperclip                      |
| confirm | the `draft` text in a `field` box (`white-space: pre-wrap`), Yes / No options, evidence, free answer with the paperclip |
| text    | evidence, free answer prefilled with the recommended answer, the paperclip                                       |
| attach  | evidence and one `Dismiss` button (a worker on "input needed", or an untrusted workspace: only `claude attach gh-<n>` or the terminal can answer) |

A worker's permission prompt is not a question: it has its own card, below.

`RECOMMENDED` sits at the right end of its option (`rec-tag`, mono 13px, gold).

Attach, design P1 "Clip in the field" (attach canvas, chosen 2026-10-28), only with the `assets` capability; without it the free answer is the plain input before Send and nothing is reserved:

- **Paperclip**: a `<button>` (`clip`, `pick-files`) inside the answer field's end, before Send, no row of its own. The field (`field`) carries the 1px `line` border and min-height 44; the input inside has none. The clip is 44 px wide and the field's full height, a 20 px cyan paperclip icon, focus ring `cyan-hover` inset 2 px. Name `Attach files`, `Attach files, n chosen` once files wait (the gold count `n` beside the icon is `aria-hidden`); described by a hidden line `Images, PDF, text, Markdown, CSV or JSON; up to 20 MiB each (SVG 2 MiB), 8 files at most.` Tab order: answer, paperclip, Send. Disabled with the form while it sends.
- **Chips** (`chips`, `Files to send`): only once files wait, under the field. Each chip: `field` box, 1px `line` border, min-height 44 on every width, a 16 px type icon (image or file, cyan), the name cut with an ellipsis (full name in `title`), the size in muted mono, and a 44 × 42 remove button named `Remove <name>`. Removing a chip moves the focus to the paperclip. The design drew 32 px chips on desktop; the build keeps 44 for the touch target, so two chips with long names wrap to two lines in the 418 px card.
- **Upload progress** on the chip after Send: a chip still uploading shows `uploading` with a `cyan-dim` border and a 2 px cyan bar sweeping its bottom edge (static under `prefers-reduced-motion`); a chip already uploaded shows `sent`; no remove buttons while it uploads.
- **Errors on the card**, red 14 px under the chips (`attach-error`, `role="alert"`), and in the top banner too: `Attachment not added: <name>: this type is not accepted`, `… is empty`, `… is larger than n MiB`, `<name>: at most 8 files` (several refused files joined with `; `); `Attachment not uploaded: <reason>`; `Type an answer to send the attachments`. The next pick, a remove or a send clears it.
- Paste and drop on the field (the input and the paperclip) add files too.

Measured in Chrome on `test/fixtures/seed.html`, first card (choice), before → after: 1440 empty 484 → 432 px, two chips 546 → 534, one chip and a refused file 546 → 512 (the error is now on the card); 390 empty 507 → 455, two chips 631 → 557. Add dialog: 1440 empty 370 → 316, 390 empty 412 → 358, 390 two chips 536 → 462.

Answered and dismissed questions fold to one row after the open cards: `panel` background, 1px `line` border, min-height 44. Head in muted mono 13px uppercase with a cyan `+ ` (`- ` when open): `ANSWERED · DEMO-101 · 10:22` or `DISMISSED · …`; at the right `Sent to Jarvis hh:mm` in cyan when relayed; the answer on a second line, one line with an ellipsis. Opening a row shows the read-only card (no buttons, the chosen option with a cyan border).

Delay line by state: open as in row 7; answered and woken `Sent hh:mm. Jarvis woke at hh:mm.`, answered and not woken `Sent hh:mm. Jarvis reads it at hh:mm.`; after that wake `Waiting for Jarvis.`; relayed `Sent to Jarvis hh:mm.`; dismissed `Dismissed.`

## Permission card

A worker (`gh-<n>`) waits on a permission prompt for one tool call (`kind: "permission"`, `docs/skill-contract.md`, Permission prompts). The user approves the exact command, so the card is built around it, not around a question: no options, no `RECOMMENDED`, no free answer. `permissionMarkup` in `src/page.js`, `.card.permission` and `.perm-*` in `src/hud.css`.

Frame: the `.card` box (padding 20, 14 on the phone; gap 12, 10 on the phone) with a 1px `cyan` border, a 4px `cyan` left edge and `cyan-tint` background, where a question is gold on `gold-tint`. Cyan is the page's action colour; red stays for blocked and Stop, green for merged.

| Order | Part | Detail |
| ----- | ---- | ------ |
| 1 | Label row | a 16px lock icon (inline SVG, `aria-hidden`) and `PERMISSION · demo-101 · gh-101` in cyan mono 13px uppercase; right: `asked 10:31` muted |
| 2 | Title | `gh-101 asks to run a command` (another tool: `gh-101 asks to use WebFetch`), Chakra Petch 600, 20px (18 phone) |
| 3 | Command | `<pre class="perm-command">`: `field` box, 1px `line` border, padding 12, Share Tech Mono 15px (14 phone), `white-space: pre-wrap`, `overflow-wrap: anywhere`: it wraps and is never cut, so no width scrolls; selectable; focusable (`tabindex=0`) with the name `Command` |
| 4 | Facts | a `<dl>`: `REASON` the worker's stated reason, `IN` the cwd (mono), `ALSO OPENS` a directory outside the worktree the approval adds (`--add-dir`), only when Jarvis wrote `addDir`. Terms muted mono 13px, 88px wide; values 14px, wrap anywhere |
| 5 | Actions | `Allow` (`.btn.solid`) and `Deny` (`.btn`), 120px wide each on desktop, half the row each on the phone; 44px high |
| 6 | Answer in a terminal | a `+`/`−` disclosure button (44px high, cyan mono 13px, `aria-expanded`, `aria-controls`); open: `claude attach gh-101` in a `field` box (`user-select: all`), `Copy` (`Copied` after) and `Answered there` (a `dismiss` doc). Its open state lives in the page, so a snapshot does not close it |
| 7 | Delay line | cyan 14px: `Your decision wakes Jarvis.` (an approval wakes Jarvis at once); `Jarvis reads your decision at the next wake, hh:mm.` when the page cannot wake Jarvis |

Order and counts: permission cards come first in the question column, before every question whatever their age, filtered to the selected item like questions (`questionsFor`). `Question n of N` counts the questions only. The item's cell says `PERMISSION` (`ALLOW?` on a phone) in a dashed cyan ring on `cyan-tint`, the card's colour, apart from the gold questions and the solid ring of a selected cell; it ranks first like a question, wins over the item's questions, and the header says `WAITING` with the gold triangle turning, as for a question (`asPermissionHex`, `isAskingCell`). An open permission card does not hold back the wake of an answer (`othersAwaitAnswer`).

States:

| State | Visual |
| ----- | ------ |
| Open | as above |
| Writing | Allow, Deny and Answered there disabled; one press writes one doc |
| Decided | the card folds into a row (`row`, as an answer): `ALLOWED · DEMO-101 · 10:35` or `DENIED · …`, the command on the second line, `Sent to Jarvis hh:mm` once Jarvis took it; the focus moves to the row's toggle. Opened, the row shows the read-only card: label, title, command, facts, `You allowed it 10:35` (cyan mono 14px), Jarvis's note (`allowed, gh-101 resumed`), the delay line |
| Answered in a terminal | the row says `DISMISSED`; the read-only card says `Answered in a terminal` |

Sound: a new permission prompt chimes and says `Sir, a worker asks your permission.` (`spokenLine("permission")`), before the question count. It has no clip yet (`scripts/voice-clips.mjs` lists the phrase; generating it needs `kokoro-js`), so a batch that holds it is spoken by the browser voice.

Motion: the card enters like a question card (`.card.enter`), off under `prefers-reduced-motion`.

Measured in Chrome on `test/fixtures/seed.html` (2026-10-28): 1440, card 450 × 577 with the terminal part open, command box 116 high for a 140-character command, no scroll in it; 390, card 358 wide, page `scrollWidth` 390, every button 44 high.

## QA card

A worker's change waits on manual QA before its PR (`kind: "qa"`, `docs/skill-contract.md`, Manual QA). The QA agent wrote the plan; the user runs each test by hand on the worker's dev server. Chosen on 2026-10-29 from five proposals (the design canvas "Jarvis HUD — QA card"): a checklist in the question column, with one test open at a time, so other items' questions stay answerable beside it.

Frame: the gold `.card` of a question.

| Order | Part | Detail |
| ----- | ---- | ------ |
| 1 | Label row | `QA · demo-105` gold mono 13px uppercase, `· round 2` after a FAIL; right: `ready 11:26` muted |
| 2 | Title | the plan's `question`, e.g. `Test the Export button: 5 tests` |
| 3 | Environment | `<dl class="qa-env">`, `field` box: `OPEN` the URL (a link), `BUILD` the short SHA, `LOG IN AS` the role and account; each only when given |
| 4 | Evidence | the plan's coverage sentence |
| 5 | Tests | one `<li>` per test. The open one (`qa-current`, gold border on `gold-tint`, `aria-current="step"`): a gold ring dot, the id, the title (16px 600) and `criterion · role` muted; the steps as a numbered list; `EXPECTED` with the result on `cyan-tint` with a 3px cyan left edge; `Pass` and `Fail`, half the row each, 52px high, outlined green and red, filled when pressed (`aria-pressed`). Fail opens `What went wrong in QA2` and a textarea with a red border, focused. Every other test is one 44px button row: dot (green pass, red fail, hollow untested), id, title, and `PASS`, `FAIL` or `OPEN`; a FAIL row shows its note in red. A press opens it |
| 6 | Tally | `2 of 5 tested · 1 pass · 1 fail`, mono 13px, green and red |
| 7 | Send | the paperclip, then `Send results` (`.btn.solid`); off until every test is marked or one fails, with `Mark every test, or fail one, to send.` beside it |
| 8 | Delay line | as a question's |

The open test is the first unmarked one; after a Pass the next one opens and takes the focus. Send writes one `answer` whose text is `QA1 PASS` / `QA2 FAIL: <note>` lines; the closed row joins them with ` · `. A PASS kept from an earlier round counts as marked. A plan with no usable test (no id or title) falls back to a question with a free answer.

## Gates

The focused PR's four merge gates as one ring, and whose move it is as one sentence (board 6, "Ring + move", of the gate proposals canvas). The ring answers how close the PR is; the sentence answers who or what holds it. No gate label is left to decode, and checks show a state, never a count: a count would need Jarvis to write, and wake, per finished check, and the page cannot ask GitHub itself.

### Data

`pr.gates` holds four words, `pr.wait` whose move (`docs/skill-contract.md`). Jarvis copies both from `scripts/pr-facts.mjs`'s `hud` (G1 to G3) and its design check (G4), and writes each only when it changed.

| Gate | Arc (clockwise from the top) | Words                                     | Ring label                                                                                  |
| ---- | ---------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------- |
| G1   | 4° to 86°                    | `ok`, `conflict`                          | `no conflict`, `merge conflict`                                                             |
| G2   | 94° to 176°                  | `ok`, `run`, `red`, `na` (no check yet)   | `checks green`, `checks running`, `checks red`, `no checks yet`                             |
| G3   | 184° to 266°                 | `ok`, `wait`, `stale`, `changes`          | `review approved`, `review waiting`, `review needs a fresh approval`, `changes requested`    |
| G4   | 274° to 356°                 | `ok`, `differs`, `run`, `na` (no design)  | `design pass`, `design differs`, `design check running`, `no design`                        |

G1 shows `conflict` only on CONFLICTING or DIRTY: a BLOCKED merge state fails the G1 boolean (the merge rule still reads `pr-facts`'s booleans) but is the other gates' doing. An item written before the words carries booleans: true is `ok`, false the gate's failing word (`conflict`, `red`, `wait`, `differs`), null `na`; it renders, and its sentence is derived from the words.

Arc tone: `ok` green; `conflict`, `red`, `changes`, `differs` red (solid); `wait`, `stale` cyan; `run` cyan dashed; `na` slate dotted.

### Whose move

`pr.wait` is `{owner, who, text}`, first match in `pr-facts`: Jarvis fixes (the conflict, the failing checks by name, at most two, else "the failing checks", a reviewer's changes, the open threads); the earlier approver approves the new head; the user decides a merge without required reviews; the requested reviewer approves the head; a second reviewer approves; the user names a reviewer; checks are running or have not started; Jarvis merges. The review comes before running checks: CI needs nobody. Once G1 to G3 pass, the page lets G4 decide (`Jarvis fixes the design`, `Jarvis checks the design`).

| Owner      | Chip       | Cell line 3  | Tone                                                    |
| ---------- | ---------- | ------------ | ------------------------------------------------------- |
| `reviewer` | `REVIEWER` | `on reviewer-a`  | cyan on `cyan-tint`                                     |
| `jarvis`   | `JARVIS`   | `on Jarvis`  | red on `red-tint` while a gate is red; green on `hex` when it merges |
| `ci`       | `CI`       | `on CI`      | cyan on `cyan-tint`                                     |
| `you`      | `YOU`      | `on you`     | gold on `gold-tint`                                     |

A merged item shows `Merged` in green, no chip. A PR whose four gates are all `na` or null with no `pr.wait` (the board read writes it so, before Jarvis's first `pr-facts`) shows `Gates not read yet`, no chip, no score, and `on Jarvis` in its cell. The sentence's subject (the login, `Jarvis`, `Checks`, `You`) takes the tone; the rest is `text`. The sub line under it lists what is left after this move (`then a fresh approval`), or `the rest is clear` (`all gates clear` when every gate passes), then `no design` and `reminded` (chased) when they apply.

### Where

| Where                       | Form                                                                                                                                                                             |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Desktop, under the reactor  | strip `min(440px, 100%)`: ring 132 × 132 (halo r58 `cyan-dim` dotted, track r46 `hex`, arcs stroke 9), `#120` and `3/4` (gates passed of those that apply) in its centre; beside it, gap 18: `NEXT MOVE` label and owner chip (26px, mono 13), the sentence (17px 600), the sub line (mono 13 muted). Under 440px the move wraps under the ring |
| Hex cell line 3 (review)    | mini ring 26px (viewBox 30, r11, stroke 3.5, track `field`) and `on <owner>` in the owner tone; the cell's name adds the ring label and `on reviewer-a`                              |
| Phone                       | one line: mini ring 30px (track `hex`) and `#120 · <sentence>`, mono 14                                                                                                          |
| TLDR status line            | `REVIEW · reviewer-a approves the head`: `pr.wait`'s sentence is the in-review item's default `next`                                                                                 |

The big ring is `role="img"` with the label `PR #120: no conflict, checks green, review waiting, design pass`; the phone's mini ring carries the label without the number; the cell's mini ring is hidden from the accessibility tree (the cell's name has it). A running arc crawls on the big ring only (`gate-crawl`, 0.9s linear, dash 6 4) and stands still under `prefers-reduced-motion`; the mini ring's running arc is dashed 2 1.5 and never moves. State is in the label and the sentence, not only the colour.

## Selected panel

Today `src/page.js` draws a `panel` under the hive: head `SELECTED · <WORD> · <repo-n>`, the title, `next` in muted, and the item controls (blocked or failed: Retry, Skip; in review on the phone: Chase now; rejected request: the note and Dismiss).

**Proposal** (user comment 2026-10-28): remove that box on desktop and phone; the TLDR panel carries the status and the controls.

- Status line right under the TLDR head: the cell word and the item `next`, e.g. `QUESTION · waits for a human approval on the head`; mono 13px (14px phone), the word uppercase; colour = the cell tone (gold 11.15, red 6.56, cyan 11.97, green 12.26, muted 7.92 on `field`).
- Foot under History: the item controls (Retry, Skip, Dismiss for a rejected request); Chase now is in the header (below); 1px `line` top border, padding-top 8, flex gap 8 (2-column grid on the phone).
- The gates strip keeps only the ring and whose move.
- With the box gone, the hive takes the full column height (proposal, user comment 2026-10-28):

```css
.panel-slot:empty {
  display: none;
}
@media (min-width: 1200px) {
  .hive {
    flex: 1 1 auto;
    height: auto;
    min-height: 0;
  }
}
```

```css
.tldr-status {
  font-family: var(--font-mono);
  font-size: 13px;
  letter-spacing: 0.06em;
}
.tldr-status .status-word {
  text-transform: uppercase;
  letter-spacing: 0.12em;
}
.tldr-status.tone-gold {
  color: var(--gold);
}
.tldr-status.tone-red {
  color: var(--red);
}
.tldr-status.tone-cyan {
  color: var(--cyan);
}
.tldr-status.tone-green {
  color: var(--green);
}
.tldr-status.tone-muted {
  color: var(--muted);
}
.tldr-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
}
@media (max-width: 1199px) {
  .tldr-status {
    font-size: 14px;
  }
  .tldr-actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }
}
```

### History collapse

User comment 2026-10-28: more room on the right for the questions.

- History head: `History · last hh:mm` (label style) with a toggle at its right: a 24 × 24 square, 1px `line` border, mono 16px `−` when open and `+` when collapsed, `aria-expanded`, `aria-controls` on the list. The square sits in a transparent 44 × 44 button (margin −10px), so the touch target stays 44px. Collapsed: only the head row shows.
- Collapsed is the default, for the item panel and the request panel alike. A viewer who expands it keeps it expanded: the state is stored as `jarvisHud.historyCollapsed` (`"false"` after an expand); only `"false"` opens it on load.

```css
.history-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 24px;
}
.history-toggle {
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  margin: -10px -10px -10px 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--cyan);
  cursor: pointer;
}
.history-toggle-box {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border: 1px solid var(--line);
  font-family: var(--font-mono);
  font-size: 16px;
  line-height: 1;
}
.history-toggle:hover .history-toggle-box {
  border-color: var(--cyan-hover);
  color: var(--cyan-hover);
}
.history-toggle:focus-visible {
  outline: none;
}
.history-toggle:focus-visible .history-toggle-box {
  outline: 2px solid var(--cyan-hover);
  outline-offset: 2px;
}
.history[data-collapsed] .history-lines {
  display: none;
}
```

### Header controls and popover

Chase now and Wake Jarvis now sit together in the header (`.controls`, grid area `controls`, between Engage audio and Stop run; on the phone a full-width row under the header, 2 columns). Both are `.btn`. A control that cannot act keeps its focus and its popover: `aria-disabled="true"` (never `disabled`), drawn like a disabled button (`line` border, `muted` text, no hover colour).

- **Chase now** acts on the selected item. When it cannot act, its popover gives the reason: `Chase waits for business hours` (outside Monday to Friday 08:00 to 17:00), `A chase is queued for this item` (label `Chase queued`), `The selected item has no pull request`, `Select an item to chase`, or the view-only line. No `title`, no inline note.
- **Wake Jarvis now** shows only while something waits for Jarvis (inbox docs without `doneAt`). The count sits in the button: a 22 × 22 box, 1px `gold` border, `gold` mono 13px (`aria-hidden`; the popover text names it). Phone label `Wake Jarvis`. It acts when the page can wake Jarvis (`wake.canWake`), the viewer can write, no wake is being sent, and Jarvis was not woken since the newest waiting doc. Its popover holds the status: `2 answers, 1 request for Jarvis · Jarvis reads them at hh:mm`, or `… · woke it hh:mm` after a wake. The sticky wake bar over the question cards is gone; the per-card delay lines stay.

Popover (one component, `.pop` in a `.pop-anchor` around the control):

| Part     | Style                                                                                                                                      |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Box      | `panel` background, 1px `line` border with a `gold` top edge, padding 10px 12px, gap 4, shadow `0 10px 24px rgba(0,0,0,.55)`, radius 0     |
| Notch    | triangle 14 × 8 toward the control, `gold` outline filled with `panel`, 18px from the aligned edge                                       |
| Label    | mono 13px (14px phone), uppercase, letter-spacing .12em, `gold`: `CHASE`, `INBOX`                                                          |
| Text     | mono 13px (14px phone) / 1.4, `text` (14.87:1 on `panel`)                                                                                 |
| Place    | 10px under the control (a transparent bridge, so the pointer can move onto it), right-aligned to it; on the phone the left control's popover is left-aligned; `max-width: min(340px, 100vw - 32px)` |
| Opens    | mouse hover (`pointerType` mouse only, so a tap leaves no sticky hover), keyboard focus (`:focus-visible`), a tap on a control that cannot act |
| Closes   | pointer or focus leaving, a second tap, a tap outside, Escape (hidden until the pointer or focus comes back)                              |
| Screen reader | `role="tooltip"`; the control's `aria-describedby` points at the text                                                                |

A tap on a control that can act acts (chases, wakes) and opens nothing; once it cannot act (a chase queued, Jarvis woken), the next tap shows why.

```html
<div class="pop-anchor" data-part="wake-anchor">
  <button class="btn wake" type="button" data-testid="wake" data-action="wake" aria-describedby="wake-text" aria-disabled="false">
    <span class="wide-only">Wake Jarvis now</span><span class="narrow-only">Wake Jarvis</span><span class="wake-count" aria-hidden="true">2</span>
  </button>
  <div class="pop" data-part="wake-note" role="tooltip">
    <div class="pop-box"><span class="pop-label">Inbox</span><span class="pop-text" id="wake-text">1 command, 1 request for Jarvis · Jarvis reads them at 10:32</span></div>
  </div>
</div>
```

The CSS is in `src/hud.css` (`.controls`, `.wake-count`, `.pop*`).

## Dialogs

Native `<dialog>`, modal: `panel` background, 1px `line` border, padding 20, width `min(460px, 100vw - 32px)`; backdrop `scrim`. Title Orbitron 500 17px, letter-spacing .08em. Fields: `field` background, 1px `line`, min-height 44, padding 10px 12px, 16px. Actions right-aligned: Cancel, then the solid primary. Escape closes and returns focus to the opener.

| Dialog         | Opened by    | Content                                                                                                                   | Writes                                                |
| -------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| Add for Jarvis | the ADD tile | label `Issue URL, #number, or a description`; textarea (4 rows, required) with the paperclip at its bottom right; help line; chips; error line; Cancel, Add | a `request` inbox doc (attachments as asset ids) |
| Settings       | the cog      | label `Agents working at once`; the stepper; note `Jarvis applies this at its next wake.`; Cancel, Save                   | a `settings` inbox doc `{maxWorkers}`                     |

Add dialog (proposal, user comment 2026-10-28): no Repository field; Jarvis infers the repository from the link or the text, and rejects the request with a note when it cannot. Under the textarea a help line, `dialog-note` (14px, muted, 7.23:1 on `panel`), tied with `aria-describedby`: `Paste an issue link, or describe the work with enough context: which app or repository, what to change, and why.` The page today still has the Repository input (default `acme-corp/frontend`, remembered as `jarvisHud.repo`).

Attach in the Add dialog is the same control as on a card: the paperclip sits inside the textarea at its bottom right (the textarea gets 52 px right padding and no resize grip, which the clip would cover), the chips come after the help line, and refusals and upload failures show in the dialog's error line (`add-error`) as well as the banner. Tab order: textarea, paperclip, chips, Cancel, Add. Without `assets` the clip is hidden and the textarea keeps its normal padding and resize.

Settings stepper (proposal, user comment 2026-10-28), in place of the number input:

```css
.stepper {
  display: grid;
  grid-template-columns: 44px minmax(0, 1fr) 44px;
  height: 44px;
  border: 1px solid var(--line);
  border-radius: 0;
  background: var(--field);
}
.stepper-btn {
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--cyan);
  font-family: var(--font-mono);
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
}
.stepper-btn:first-child {
  border-right: 1px solid var(--line);
}
.stepper-btn:last-child {
  border-left: 1px solid var(--line);
}
.stepper-btn:hover:not(:disabled) {
  background: var(--cyan-tint);
  color: var(--cyan-hover);
}
.stepper-btn:disabled {
  color: var(--slate);
  cursor: not-allowed;
}
.stepper-btn:focus-visible {
  outline: 2px solid var(--cyan-hover);
  outline-offset: -2px;
}
.dialog .stepper input {
  width: 100%;
  min-width: 0;
  min-height: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 16px;
  text-align: center;
  font-variant-numeric: tabular-nums;
  appearance: textfield;
}
.dialog .stepper input::-webkit-inner-spin-button,
.dialog .stepper input::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
.dialog .stepper input:focus-visible {
  outline: 2px solid var(--cyan-hover);
  outline-offset: -2px;
}
```

```html
<div class="stepper" role="group" aria-label="Agents working at once">
  <button
    class="stepper-btn"
    type="button"
    aria-label="Fewer agents"
    aria-controls="max-workers"
  >
    −
  </button>
  <input
    id="max-workers"
    name="maxWorkers"
    type="number"
    inputmode="numeric"
    min="1"
    max="4"
    step="1"
    required
  />
  <button
    class="stepper-btn"
    type="button"
    aria-label="More agents"
    aria-controls="max-workers"
  >
    +
  </button>
</div>
```

`−` is disabled at 1, `+` at 4. A typed value outside 1 to 4 keeps the dialog open (`Enter a whole number from 1 to 4.`). Without a settings doc the value is 2.

## Start screen

Chosen design (canvas "Jarvis start and workflows", 2026-10-28): 1.1 Scope launcher, with 1.2's line grammar in its field and no Recent row; 2.2 profile registry with 2.4's chase and Copilot toggles only.

**When.** `hud/state` has no `run`; or `run.state` is `stopped` and the viewer pressed **New run** (header, in the Stop slot) or a `start` doc waits (`doneAt` null). Never before both first snapshots arrive. While it shows: `data-view="start"`, `data-state="standby"`, the run-state word `STANDBY`, the run line `No run` (or `Last run stopped · <scope> · <profiles> · last wake hh:mm`), and the hive, reactor, Chase, Wake, Stop and the gear are hidden. **Back to the last run** closes it over a stopped run.

**Layout at 1440.** One column, max width 1040, gap 20: the title `What do you want to do?` (Orbitron 500, 22px); five scope cards in one row (12 gap, min height 96, panel ground, 1px `--line`; the pressed card `--cyan` border on `--cyan-tint`; title mono 14 uppercase cyan, detail 14 muted); the form panel (padding 20): the card's field label, one 48px mono input, the parse line, the workflow rows, then one row of the Chase and Copilot switches, the Workers stepper (1 to 4, default 2) and **Start run** (solid, min width 160, right). Below, when no session can be woken, the gold command box.

**Layout at 390.** Gutter 16, gap 14; cards in two columns (padding 10, detail 13); switches and **Start run** full width; the command wraps (`overflow-wrap: anywhere`). No horizontal scroll (measured: scrollWidth 390).

| Card | Field label | Placeholder | A bare value means |
| --- | --- | --- | --- |
| My iteration | Project | `owner/number or project URL` | `{type: project, project, query: "iteration:@current assignee:@me"}` |
| Epic, start to end | Epic | `owner/repo#n or issue URL` | `{type: epic, ref}` |
| Label or milestone | Label or milestone | `label:bug in owner/repo · milestone "v2" in owner/repo` | `{type: repo, repo, label or milestone}` |
| Hand-picked issues | Issues | `owner/repo#4 #7 other/repo#12` | `{type: list, refs}` |
| Project view | View | `owner/number view 3 label:bug, or view URL` | `{type: project, project, view, query}` |

Every field takes the whole line grammar (`src/scope.js`, `parseScopeLine`): `epic …`, `my iteration …`, `label:… in …`, `milestone "…" in …`, `… view N …`, refs with `#n` shorthand, and pasted URLs (issue, issues search `?q=`, project, project view with `filterQuery`). A keyword or a URL wins over the card, and the pressed card follows the parse. The parse line reads `UNDERSTOOD <scope label>` (cyan), a red reason (`Add label:… or milestone "…" to the repository`), or, empty, a muted hint. **Start run** is disabled until a scope parses.

**Workflow rows.** One per target: each repository of the scope, `owner/*` for a project. `<target> → <profile>`, then chips (mono 13, 1px `--line`): the worker skill (`/fix-issue`, or `own plan`), the reviewer source, the merge method, `rc/x.y cherry-pick`, `design check`; gold chips for `default` and for each `confirm` entry of the profile. An epic adds "Sub-issues in other repositories get theirs when Jarvis starts." Without `profiles.json` the row says "Resolved when Jarvis starts." The page's prediction comes from the same files Jarvis resolves; Jarvis's `run.workflows` is the one that counts.

**Switches.** `role="switch"` buttons, 44px: a 34×18 track, the knob cyan when on. Chase shows the channel and hours (`Slack DM Mon-Fri 08-17`); Copilot `review Opus-tier items` or `review every PR`. On by default where a workflow has them; disabled with `none in this workflow` where none does.

**Start.** Writes one `start` inbox doc and wakes Jarvis at once (comment `Jarvis: 1 start in the HUD inbox.`). The status line under the form: gold `Queued hh:mm: <scope>. Jarvis starts on it in about half a minute.`, or `… once you run the start command.` without a session; red `Jarvis did not start <scope>: <note>` for a rejected scope.

**Command box** (`canSendToClaude()` is not `available`): gold border on `--gold-tint`, a lead line ("No Jarvis watching this page. Start writes your choice to the inbox; run this once in a terminal, from any directory, and Jarvis starts on it."), a **jarvis-hud folder** label over a mono text field (placeholder `/path/to/jarvis-hud`, at least 44 px tall, 16 px text; the viewer's own folder, kept in their localStorage; the command shows `<path to jarvis-hud>/skill` while it is empty), the start command in a mono box with `user-select: all`, and **Copy start command** (`Copied` after). The URL is `data-hud-url` on the page root, set at publish.

Shots (HeadlessChrome, 2026-10-28, seed `?run=none&session=none`, then the line `acme-corp/frontend#13800 globex-inc/portal#12 acme/demo#4`): 1440x900 fits in the viewport; 390x844 scrolls to 1586px with the chips; every target 44px or taller.

## Countdown

Text `mm:ss` to `run.nextWake`, updated each second. At 00:00 it shows `due`, until `lastWake` changes. The delay line in the question card repeats the wake time.

## Controls

| Control      | Place                                                                                                                   | Writes                                        | Pending state                                                                                                          |
| ------------ | ----------------------------------------------------------------------------------------------------------------------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Engage audio | header                                                                                                                  | nothing (unlocks audio)                       | label becomes `Audio on`                                                                                               |
| Stop run     | header right; phone: last element, full width `Stop run after this wake`                                                | a `command` inbox doc, type stop             | label `Stopping after this wake`, disabled                                                                             |
| Retry        | selected panel of a blocked or failed item                                                                              | a `command` inbox doc, type retry, item       | button text `Retry queued`, disabled                                                                                   |
| Skip         | same                                                                                                                    | type skip                                     | `Skip queued`                                                                                                          |
| Chase now    | header between Engage audio and Wake Jarvis now; phone: the controls row under the header                               | type chase, the selected item                 | `Chase queued`; `aria-disabled` with the reason in its popover (no selected item with a PR, a chase queued, outside business hours, view only) |
| Wake Jarvis now | header beside Chase now, only while something waits for Jarvis; count in the button                                    | a comment to Jarvis's session (`sendToClaude`) | `aria-disabled` while it cannot wake Jarvis, while sending, after a wake, or view only; the status line in its popover |
| Settings     | header cog                                                                                                              | a `settings` inbox doc                        | dialog; disabled without db or in view only                                                                            |
| ADD tile     | first hive cell                                                                                                         | a `request` inbox doc                         | dialog; disabled without db or in view only                                                                            |
| Dismiss      | attach-kind card; rejected request panel                                                                                | a `dismiss` inbox doc; the request's inbox doc deleted | button disabled while it writes                                                                                        |
| Allow, Deny  | permission card                                                                                                         | an `approval` inbox doc (`decision`), wakes Jarvis at once | both disabled while it writes; the card folds to an `ALLOWED` or `DENIED` row                                      |
| Answered there | permission card, inside "Answer in a terminal"                                                                        | a `dismiss` inbox doc                         | disabled while it writes                                                                                               |
| Attach       | paperclip in the Add dialog's textarea; paperclip in a card's free answer                                               | assets upload, ids in the doc                 | chips until sent; uploading / sent on the chip; errors on the card or dialog                                           |

All commands are inbox docs, pending until Jarvis sets their `doneAt`; the page shows the queued text until then. Every write is a new inbox doc (`docs/skill-contract.md`, The inbox).

## Motion

| Motion                    | Trigger                             | Duration                             | Reduced-motion variant              | Mechanism                                                    |
| ------------------------- | ----------------------------------- | ------------------------------------ | ----------------------------------- | ------------------------------------------------------------ |
| Gold triangle turns       | a question is open                  | 60s per turn, linear, loops          | stands still                        | SVG `<g>` rotate, `transform-box: view-box`, CSS keyframes   |
| Tick ring turns           | run not stopped or offline          | 90s per turn, linear, reverse, loops | stands still                        | CSS `spin` on the `.ticks` circle, `transform-box: view-box` |
| Core state crossfade      | `run.state` changes                 | 400ms ease-out                       | switches at once                    | CSS transition on opacity, fill, stroke of the core          |
| Gold triangle breathes    | a question is open                  | 2.4s ease-in-out, loops              | steady at opacity 1                 | CSS opacity keyframes                                        |
| Core triangle steps 120°  | `run.lastWake` changes              | 600ms ease-out, once                 | no turn; the wake time text changes | SVG `<g>` rotate, class added on snapshot                    |
| Count arcs grow or shrink | counts change                       | 400ms ease-out                       | set at once                         | CSS transition on `stroke-dasharray`                         |
| Hex cell flip             | the item's state changes            | 300ms rotateY, once                  | colour and word change at once      | CSS 3D transform on the cell                                 |
| Card enters               | new open question                   | 250ms fade and 8px rise              | appears at once                     | CSS keyframes                                                |
| Hive cell hover           | pointer over a cell (hover devices) | 160ms: glow in the cell's tone (cyan, gold, red); the ring (the Add tile's dashed outline, lit) grows to 1.05 behind the cell (1.02 on press) and the cell rises above its neighbours (`z-index: 2`); the text never scales | colour and glow only, no scale       | CSS transitions, `@media (hover: hover)` |
| Waiting cell              | an open question or permission prompt | gold ring breathes (2.8s); permission dashes crawl (1.6s per dash) | still ring                          | CSS keyframes, `@property --perm-turn` |
| Row folds in              | a question is answered or dismissed | 250ms, rows 0fr to 1fr, fade         | switches at once                    | CSS keyframes on `grid-template-rows`                        |
| Row unfolds               | the row toggle opens                | 250ms, rows 0fr to 1fr, fade         | opens at once                       | CSS keyframes                                                |
| Cog turns 45°             | hover or focus on Settings          | 200ms ease-out                       | no turn                             | CSS transition on the SVG                                    |
| Running checks crawl      | a gate word `run` on the big ring   | 0.9s linear loop, dash offset -10    | dashed arc, still                   | CSS keyframes `gate-crawl`                             |

Reduced motion: `@media (prefers-reduced-motion: reduce)` turns every animation off. State is readable without motion: the gold card, the `WAITING` word and the countdown text.

## Contrast (WCAG 2, computed by script)

| Foreground                          | Background                     | Ratio |
| ----------------------------------- | ------------------------------ | ----- |
| text `#DCEAF5`                      | field `#05090F`                | 16.28 |
| muted `#8FA6BA`                     | field                          | 7.92  |
| cyan `#4FD8FF`                      | field                          | 11.97 |
| gold `#F2B84B`                      | field                          | 11.15 |
| red `#FF5A66`                       | field                          | 6.56  |
| green `#5BE39A`                     | field                          | 12.26 |
| text                                | panel `#0B1622`                | 14.87 |
| muted                               | panel                          | 7.23  |
| red                                 | panel                          | 5.99  |
| text                                | gold-tint `#17130A`            | 15.11 |
| muted                               | gold-tint                      | 7.35  |
| gold                                | gold-tint                      | 10.35 |
| text                                | red-tint `#1A0D12`             | 15.43 |
| muted                               | red-tint                       | 7.50  |
| red                                 | red-tint                       | 6.22  |
| text                                | hex `#0C1C2A`                  | 14.10 |
| muted                               | hex                            | 6.86  |
| cyan                                | hex                            | 10.37 |
| gold                                | hex                            | 9.66  |
| green                               | hex                            | 10.62 |
| red                                 | hex                            | 5.68  |
| field `#05090F`                     | core-hot `#DFF8FF`             | 18.06 |
| field (button text)                 | cyan (solid button)            | 11.97 |
| field (button text)                 | cyan-hover (solid hover)       | 14.61 |
| cyan-hover `#9BE8FF` (focus, hover) | field                          | 14.61 |
| cyan-hover                          | panel                          | 13.35 |
| cyan-hover                          | hex                            | 12.66 |
| cyan-hover                          | gold-tint                      | 13.56 |
| cyan                                | panel                          | 10.94 |
| cyan                                | gold-tint                      | 11.11 |
| cyan                                | cyan-tint `#0D2A3A` (proposal) | 8.94  |
| cyan-hover                          | cyan-tint                      | 10.91 |
| muted                               | cyan-tint                      | 5.91  |
| text (permission card)              | cyan-tint                      | 12.15 |

All pass 4.5:1. Ring arcs on `field` (graphics, 3:1): green 12.26, cyan 11.97, red 6.56; slate 2.45 is only the dotted `na` arc, whose state is in the label. The `scrim` carries no text; it dims the page behind a dialog (text becomes `#41484F`).

## Verified and unverified

| Mechanism                                                | Status                        | Evidence, or what it needs                                                                                                                                                                    |
| -------------------------------------------------------- | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Live data via `db` `onSnapshot`                          | verified                      | runtime 0.2.92 `db.d.ts:468`                                                                                                                                                                  |
| Owner check `user.isOwner()`                             | verified                      | runtime 0.2.92 `user.d.ts:46`                                                                                                                                                                 |
| Answer delay shown                                       | verified                      | brief: wake every 2 min while a question is open                                                                                                                                              |
| SVG group rotation on its centre                         | verified                      | measured with Playwright in Chrome 156 and WebKit 26.5                                                                                                                                        |
| Reduced motion stops the animation                       | verified                      | same measurement, `reducedMotion: reduce`                                                                                                                                                     |
| Hex `clip-path: polygon()`                               | verified                      | computed style in Chrome 156 and WebKit 26.5                                                                                                                                                  |
| Fonts                                                    | verified                      | all 3 families in the Google Fonts list                                                                                                                                                       |
| Phone fit                                                | verified                      | 358px content: reactor 260, hive 280                                                                                                                                                          |
| Hex tap target                                           | verified                      | 112 × 97 phone, 150 × 130 desktop, above 44px                                                                                                                                                 |
| Contrast                                                 | verified                      | table above                                                                                                                                                                                   |
| Core step 120° on a wake                                 | verified                      | Chrome 156 and WebKit: 54° at 200ms, none on first load (`test/render.spec.md`, Task 6)                                                                                                       |
| Hex flip on state change                                 | verified                      | `rotateY` on the cell, Chrome 156 and WebKit (`test/render.spec.md`, Task 6)                                                                                                                  |
| Focus ring inside a clipped hex                          | verified                      | keyboard focus in Chrome 156 and WebKit: ring `cyan-hover` (14.61:1 on `field`), cell at scale .92, ring 6 x 5.2px at 1440 and 4.5 x 3.9px at 390                                             |
| Frame rate: glow filter plus turning triangle on a phone | unverified                    | profile in iPhone Safari; fallback: drop the blur filter                                                                                                                                      |
| Sound after Engage                                       | the user checks in the viewer | headless Chrome: one context `running` after the Engage click or the first gesture (`test/render.spec.md`, Task 6)                                                                            |
| Spoken alert (`speechSynthesis`)                         | the user checks in the viewer | headless Chrome and WebKit: `speechSynthesis.speaking` true, voice `Daniel` (`test/render.spec.md`, Task 6)                                                                                   |
| Hive with more than 12 items                             | verified                      | 30 items, Chrome 156 and WebKit: 1440 hive box 380 x 590 scrolls (content 1365, 10 rows), no page scroll; 390 shows 8 cells (6 + `TODO ×5`, `MERGED ×5`), box 280 x 291, no horizontal scroll |
| Page fits the viewport at 1200px and wider; cards scroll | verified                      | 1440 × 900 and × 720: scrollHeight = clientHeight; cards 1531 / 600 (`test/render.spec.md`, Task 6b)                                                                                          |
| Add and Settings dialogs                                 | verified                      | focus, Escape, `required`, range 1 to 4, focus return (`test/render.spec.md`, Add tile and settings)                                                                                          |
| Attachments: Attach, paste, drop, thumbnails             | verified                      | real `ClipboardEvent` and `DragEvent`; doc holds ids only (`test/render.spec.md`, Attachments)                                                                                                |
| Attach P1: paperclip in the field, chips, error on the card | verified                   | headless Chrome 152, seed fixture at 1440 × 900 and 390 × 844, empty, two chips, refused file; no horizontal scroll; card heights above                                                     |
| Attachment previews from `/_blob/<id>` in the viewer     | unverified                    | local runs use fake assets; open one image in the published page                                                                                                                              |
| ADD tile look and Settings stepper (proposals)           | unverified                    | build them, then repeat the render check at 1440 and 390 and the focus check with the keyboard                                                                                                |

## Open findings (canvas review, 2026-10-28)

| Finding                                                                                                  | Rule               | Proposed fix                                                                                                                              |
| -------------------------------------------------------------------------------------------------------- | ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- |
| At 1440 × 900 the hive box cuts the last visible row through its text, with no sign that the box scrolls | no clipped content | the full-height hive proposal fits 15 cells at 1440 × 900; a longer hive still needs the box to end on a whole row or a faded bottom edge |
| The selected panel repeats the title the TLDR panel shows                                                | no duplication     | the Selected panel proposal removes the box                                                                                               |
| The hive label ends in `one cell each`                                                                   | no filler copy     | drop it                                                                                                                                   |

## Viewer checks (user, 2026-10-28)

| Check                                                                                       | Result                             |
| ------------------------------------------------------------------------------------------- | ---------------------------------- |
| Desktop Chrome, published page: load, reactor, hex, question card, answer written to the db | pass (answer read back, version 2) |
| iPhone Safari, published page: load, one-column layout usable                               | pass                               |
| Audio inside the claude.ai viewer (chime, speech after Engage)                              | to check after Task 6              |
