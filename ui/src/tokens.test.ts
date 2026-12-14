import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { contrast } from "./test-support/contrast";

/*
 * The state system's tokens (`index.css` `@theme`), against the values of the design canvas: board 0.1
 * (colours, "Motion tokens") and `flow.css`. The test reads the CSS as text and follows each `var()` chain,
 * so it pins what a token is, not what a browser makes of it.
 */

const CSS = readFileSync(new URL("./index.css", import.meta.url), "utf8");

/** The text between the braces that open at `open`, the braces of nested blocks kept. */
function blockAt(text: string, open: number): string {
  let depth = 0;
  for (let at = open; at < text.length; at += 1) {
    if (text[at] === "{") depth += 1;
    if (text[at] === "}") {
      depth -= 1;
      if (depth === 0) return text.slice(open + 1, at);
    }
  }
  throw new Error("an unclosed block in index.css");
}

const THEME = blockAt(CSS, CSS.indexOf("@theme {") + "@theme ".length);

/** The theme's custom properties: `--name` to its value text. A later duplicate would win, as in CSS. */
const PROPERTIES = new Map<string, string>(
  [...THEME.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((match) => [match[1]!, match[2]!.trim()] as const),
);

/** A token's value with every `var()` of it followed, so a semantic token ends in a primitive's value. */
function resolve(token: string): string {
  const value = PROPERTIES.get(`--color-${token}`);
  if (value === undefined) throw new Error(`--color-${token} is not in @theme`);
  const alias = /^var\(--color-([\w-]+)\)$/.exec(value);
  return alias ? resolve(alias[1]!) : value;
}

type Stops = Record<string, Record<string, string>>;

/** A keyframes block of the theme as `{ stop: { property: value } }`, a list of stops (`0%, 100%`) split. */
function keyframes(name: string): Stops {
  const at = THEME.indexOf(`@keyframes ${name} {`);
  if (at < 0) throw new Error(`@keyframes ${name} is not in @theme`);
  const body = blockAt(THEME, THEME.indexOf("{", at));
  const stops: Stops = {};
  for (const match of body.matchAll(/([^{}]+)\{([^}]*)\}/g)) {
    const declarations = Object.fromEntries(
      match[2]!
        .split(";")
        .map((declaration) => declaration.trim())
        .filter(Boolean)
        .map((declaration) => {
          const colon = declaration.indexOf(":");
          return [declaration.slice(0, colon).trim(), declaration.slice(colon + 1).trim()] as const;
        }),
    );
    for (const selector of match[1]!.split(",")) stops[selector.trim()] = declarations;
  }
  return stops;
}

describe("the colour tokens", () => {
  test("every board colour is a primitive with the board's value", () => {
    const board = {
      // New with this task.
      "green-tint": "#0c1f16",
      "green-soft": "#7fd3a5",
      "green-edge": "#1d4430",
      "red-dim": "#b8434d",
      "cyan-orbit": "#c9f3ff",
      "slate-deep": "#24384a",
      // Already there with the board's value.
      gold: "#f2b84b",
      "gold-tint": "#17130a",
      violet: "#c39bff",
      "violet-tint": "#1a1330",
      // New with the Plan card (board 5.2, 5.9).
      "violet-edge": "#3a2f5c",
      "violet-chip": "#2a1f4a",
      "gold-soft": "#f7dca4",
      // New with the start card (board 4.4).
      "gold-edge": "#3a2f14",
      orange: "#ff8c42",
      "orange-tint": "#1f1008",
      red: "#ff5a66",
      "red-tint": "#1a0d12",
      cyan: "#4fd8ff",
      "cyan-dim": "#2a8fb0",
      slate: "#3a5266",
      muted: "#8fa6ba",
      hex: "#0c1c2a",
      green: "#5be39a",
      field: "#05090f",
    };
    for (const [name, value] of Object.entries(board)) {
      expect(PROPERTIES.get(`--color-${name}`), `--color-${name}`).toBe(value);
    }
  });

  test("every state token resolves to its board colour", () => {
    const rows: Record<string, string> = {
      "state-start": "gold",
      "state-start-tint": "gold-tint",
      "state-start-edge": "gold-edge",
      "state-review": "gold",
      "state-review-tint": "gold-tint",
      "state-review-edge": "gold-edge",
      risk: "orange",
      "state-permission": "gold",
      "state-permission-tint": "gold-tint",
      "state-plan": "violet",
      "state-plan-tint": "violet-tint",
      "state-plan-edge": "violet-edge",
      "state-plan-chip": "violet-chip",
      "attention-soft": "gold-soft",
      "state-merge": "green",
      "state-merge-tint": "green-tint",
      "state-merge-edge": "green-edge",
      "state-merged": "green-soft",
      "state-pr": "cyan",
      "state-others-ring": "cyan-dim",
      "state-orbit": "cyan-orbit",
      "state-held": "slate",
      "state-down": "red",
      "state-down-ring": "red-dim",
      "gate-off": "slate-deep",
    };
    for (const [token, primitive] of Object.entries(rows)) {
      expect(PROPERTIES.get(`--color-${token}`), `--color-${token} is a var() of a primitive`).toBe(`var(--color-${primitive})`);
      expect(resolve(token), `--color-${token}`).toBe(resolve(primitive));
    }
    expect(PROPERTIES.get("--color-state-merged-ring")).toBe("color-mix(in srgb, var(--color-green) 55%, transparent)");
  });

  test("every word colour reaches 4.5:1", () => {
    const words = [
      "state-start",
      "state-question",
      "state-review",
      "state-permission",
      "state-plan",
      "state-qa",
      "state-merge",
      "state-merged",
      "state-blocked",
      "state-working",
      "state-pr",
      "state-idle",
    ];
    for (const word of words) {
      for (const ground of ["field", "hex"]) {
        expect(contrast(resolve(word), resolve(ground)), `${word} on ${ground}`).toBeGreaterThanOrEqual(4.5);
      }
    }
    // The first eight each on their own tint; a merged cell has no tint of its own, it takes the merge green's.
    const tints: Record<string, string> = {
      "state-start": "state-start-tint",
      "state-question": "state-question-tint",
      "state-review": "state-review-tint",
      "state-permission": "state-permission-tint",
      "state-plan": "state-plan-tint",
      "state-qa": "state-qa-tint",
      "state-merge": "state-merge-tint",
      "state-merged": "state-merge-tint",
      "state-blocked": "state-blocked-tint",
    };
    for (const [word, tint] of Object.entries(tints)) {
      expect(contrast(resolve(word), resolve(tint)), `${word} on ${tint}`).toBeGreaterThanOrEqual(4.5);
    }
    // The Plan card's picked chip, and a reviewer doubt's words on the attention tint.
    expect(contrast(resolve("state-plan"), resolve("state-plan-chip")), "state-plan on state-plan-chip").toBeGreaterThanOrEqual(4.5);
    expect(contrast(resolve("attention-soft"), resolve("attention-tint")), "attention-soft on attention-tint").toBeGreaterThanOrEqual(4.5);
  });

  // Issue #34: a selected cell's 3px line lies outside its ring, where a neighbour's ring may lie beside it. In the focus
  // colour it would read 2.2:1 to red, 1.3 to gold and 1.2 to green, and no colour reads 3:1 to the field and to red
  // and gold at once. So it lies on a keyline of the hive's colour: the line keeps 3:1 to the keyline (and the hive),
  // and the keyline keeps 3:1 to every ring colour beside it.
  test("a selected cell's line keeps 3:1 against the hive, and its keyline 3:1 against every ring beside it (issue #34)", () => {
    expect(PROPERTIES.get("--color-cell-selection"), "the selection's own lever, over the focus colour").toBe("var(--color-focus)");
    expect(PROPERTIES.get("--color-cell-selection-keyline"), "the keyline is the hive's own colour").toBe("var(--color-surface-field)");
    const [line, keyline] = [resolve("cell-selection"), resolve("cell-selection-keyline")];
    expect(contrast(line, keyline), "the line on its keyline").toBeGreaterThanOrEqual(3);
    expect(contrast(line, resolve("surface-field")), "the line on the hive").toBeGreaterThanOrEqual(3);
    // Red, gold and green, and the other rings that wear a colour of their own.
    for (const ring of ["state-blocked", "state-question", "state-merge", "state-qa", "state-plan", "state-working", "state-down-ring", "state-others-ring"]) {
      expect(contrast(keyline, resolve(ring)), `the keyline beside ${ring}`).toBeGreaterThanOrEqual(3);
    }
  });

  // Issue #45, #63: an umbrella's territory is one ground, its epic cell on it in the ground's fill with the edge's rings.
  test("a territory's edge keeps 3:1 against its ground and the hive, and the epic cell's words 4.5:1 on its ground (issue #45, #63)", () => {
    expect(PROPERTIES.get("--color-territory-ground"), "the artboard's ground").toBe("var(--color-slate-deep)");
    expect(PROPERTIES.get("--color-territory-edge"), "the artboard's edge, the muted words' colour").toBe("var(--color-fg-muted)");
    const [ground, edge] = [resolve("territory-ground"), resolve("territory-edge")];
    expect(contrast(edge, ground), "the edge on the ground").toBeGreaterThanOrEqual(3);
    expect(contrast(edge, resolve("surface-field")), "the edge on the hive").toBeGreaterThanOrEqual(3);
    // The epic cell's words; its counts' coloured words lie on the hive, under it (red reads 4.0:1 on the ground).
    for (const words of ["fg", "fg-muted"]) {
      expect(contrast(resolve(words), ground), `${words} on the ground`).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe("the motion tokens", () => {
  /** The animation token as `[keyframes name, duration, timing function, rest]`. */
  function animation(token: string): string[] {
    const value = PROPERTIES.get(`--animate-${token}`);
    if (value === undefined) throw new Error(`--animate-${token} is not in @theme`);
    return value.split(/\s+/);
  }

  test("every motion token has its board timing", () => {
    const board: Record<string, string> = {
      "state-ring": "state-ring 2.4s ease-in-out infinite",
      "state-ring-fast": "state-ring 1.2s ease-in-out infinite",
      "state-glow": "state-glow 2.4s ease-in-out infinite",
      "state-glow-fast": "state-glow 1.2s ease-in-out infinite",
      "state-orbit": "state-orbit 6s linear infinite",
      "state-crawl": "state-crawl 1.5s linear infinite",
      "state-fade": "state-fade 3s ease-in-out infinite",
      "state-flash": "state-flash 600ms ease-out 1 both",
      "state-sweep": "state-sweep 800ms ease-out 1 both",
      "card-glow": "card-glow 2.4s ease-in-out infinite",
      "card-glow-fast": "card-glow 1.2s ease-in-out infinite",
      // Already there with the board's value.
      "cell-flip": "cell-flip 300ms ease-out",
      "card-enter": "card-enter 250ms ease-out",
    };
    for (const [token, value] of Object.entries(board)) {
      const [name, duration, timing, ...rest] = animation(token);
      const [wantName, wantDuration, wantTiming, ...wantRest] = value.split(" ");
      expect([name, duration, timing, rest], `--animate-${token}`).toEqual([wantName, wantDuration, wantTiming, wantRest]);
    }
  });

  test("every motion token's keyframes are the board's", () => {
    expect(keyframes("state-ring")).toEqual({ "0%": { opacity: "0.6" }, "100%": { opacity: "0.6" }, "50%": { opacity: "1" } });
    expect(keyframes("state-glow")).toEqual({ "0%": { opacity: "0" }, "100%": { opacity: "0" }, "50%": { opacity: "0.5" } });
    expect(keyframes("state-orbit")).toEqual({ to: { "stroke-dashoffset": "-300" } });
    expect(keyframes("state-crawl")).toEqual({ to: { "stroke-dashoffset": "-10" } });
    expect(keyframes("state-fade")).toEqual({ "0%": { opacity: "0.45" }, "100%": { opacity: "0.45" }, "50%": { opacity: "1" } });
    expect(keyframes("state-flash")).toEqual({ "0%": { opacity: "0" }, "13%": { opacity: "0.85" }, "100%": { opacity: "0" } });
    expect(keyframes("state-sweep")).toEqual({ from: { "stroke-dashoffset": "1" }, to: { "stroke-dashoffset": "0" } });
    const off = { "box-shadow": "0 0 0 0 transparent" };
    expect(keyframes("card-glow")).toEqual({
      "0%": off,
      "100%": off,
      "50%": { "box-shadow": "0 0 12px 0 var(--card-glow)" },
    });
  });
});
