---
paths: ["ui/src/**/*.tsx", "ui/src/index.css"]
---

The HUD is built from a shared library of small components in `ui/src/components/ui/` (the user, 2026-10-31: "a shared library of smaller components containing our custom buttons, panes, … that we reuse in the multiple places"). Load `vercel-composition-patterns` and `tailwind-css` before changing a component.

- **Look in `ui/src/components/ui/` first** (its `README.md` lists every primitive). A screen or feature component composes primitives; it does not write its own `<button>`, `<input>`, `<dialog>`, bordered panel or badge.
- **A missing primitive is added to the library first**, with its test and a line in the README, then used. Never inline a one-off "just this once".
- **Variants are closed sets** defined once in the primitive (one variants recipe per primitive), never boolean props that combine (`primary`, `small`, `danger` as separate flags) and never class strings passed in from outside. Explicit variant components beat modes (`ConfirmDialog`, not `Dialog isConfirm`).
- **The same markup or class string twice is a primitive waiting to be extracted.**
- **Accessibility lives in the primitive:** icon-only buttons take a required `aria-label`; dialogs need a title, trap focus and close on Escape; focus styles are the primitive's, not the caller's.
- `npm --prefix ui run check` enforces the library (from Plan B's primitives task on): a raw `<button>` or `<dialog>` outside `components/ui/` fails it.

## Tokens

The user (2026-11-01): "make sure we are using proper tokens for these type of things, so it's easy to switch colors/spacings by just modifying the tokens". Load `design-system-patterns` before adding or changing a value.

- **Three layers in `ui/src/index.css`:**
  - **Primitive:** the palette and scales, named by what they are (`--color-gold`, `--color-orange`). Only the semantic and component layers read them; components, recipes and scoped CSS never do.
  - **Semantic:** named by what they mean (`--color-state-question`, `--color-state-permission`, `--color-danger`, `--color-surface-panel`, `--color-fg-muted`, `--color-edge`). Components use these.
  - **Component:** only where one part needs its own lever, over a semantic token or a primitive that only it wears (`--color-reactor-housing`, `--color-reactor-shell`).
- **A meaning changes colour in one place:** a cell type, a card frame and its rows read the same semantic token, so recolouring a state is a one-line change.
- **No raw values in components:** no hex, no `rgb()`, no arbitrary colour utility (`bg-[#…]`), and no palette utility where a semantic one exists (`text-gold` for a Question is a smell; `text-state-question` is the rule). Sizes use Tailwind's default scales (spacing, text, tracking, leading, radius, container), and we invent no scales of our own. The user (2026-11-01): "dont invent multiple spacings, keep to whats there as it's a good and well-build standard set." An off-scale value is a debt, to be snapped onto the scale, not made into a token.
- **Model code names meanings, not colours:** `hexFor` and friends return a semantic tone (`"question"`, `"permission"`), never `"gold"`, so the model never decides a colour.
