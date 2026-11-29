// The size check (improvements item 13, Task 11): sizes use Tailwind's default scales
// (`.claude/rules/ui-components.md`, Tokens), so an arbitrary text size, tracking, leading,
// line-height modifier or spacing utility in `src/` fails. Item 13 snapped every one onto the
// scale (mapping Down, Ruling I-12); this keeps a new one out. Allowed by name: the three line-height
// keywords no default spells (`leading-[normal]`, `/[inherit]`, `/[normal]`) and the Reactor's three
// fluid sizes, which fit its container (the third, the model line, since user-flow parity fix 12). Geometry (`h-[…]`, `w-[…]`, `grid-cols-[…]`, `top-[…]`) is
// none of these kinds, so it is not looked at.
//
//   node scripts/check-sizes.mjs [<src dir>]
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

/** The arbitrary values allowed by name: a keyword with no default spelling, or a fluid fit. */
export const ALLOWED = new Set([
  "leading-[normal]",
  "text-[clamp(14px,3.4cqi,17px)]",
  "text-[clamp(17px,6.25cqi,30px)]",
  "text-[clamp(8px,2.5cqi,12px)]",
]);

/** The line-height modifiers allowed after a named text size: keywords with no default spelling. */
const ALLOWED_MODIFIERS = new Set(["[inherit]", "[normal]"]);

const SPACING = "-?(?:p[xytblrse]?|m[xytblrse]?|gap(?:-[xy])?|space-[xy])";

/** The CSS properties of these kinds that an arbitrary property (`[font-size:13px]`) can set. */
const PROPERTY = "(?:font-size|letter-spacing|line-height|(?:padding|margin)(?:-[a-z]+)*|(?:row-|column-)?gap)";

/**
 * A size utility of a guarded kind with an arbitrary value: a text size (a length, a CSS function,
 * or any `length:` hint; not a colour), with or without a line-height modifier, tracking, leading, a
 * named text size's `/[…]` line-height, spacing, or an arbitrary property that sets one of these.
 * Anchored: it is matched against a class's utility, its variants and `!` taken off.
 */
const OFF_SCALE = new RegExp(
  String.raw`^(?:text-\[(?:length:|[\d.]|clamp\(|calc\(|min\(|max\()[^\]\s]*\](?:\/\S+)?|tracking-\[[^\]\s]+\]|leading-\[[^\]\s]+\]|text-[a-z0-9]+\/\[[^\]\s]+\]|${SPACING}-\[[^\]\s]+\]|\[${PROPERTY}:[^\]\s]+\])$`,
);

/**
 * Two ways to cut `text` into runs that may be classes; a class is off the scale when either finds
 * it. Plain: no space, quote, backtick or brace (a template's `${…}` ends it; `["text-[13px]"]`
 * gives `text-[13px]`). Bracketed: a bracket may hold a quote, one level of brackets deep, so a
 * variant such as `data-[a="b"]:` or `[&[x="y"]]:` stays on its class.
 */
const TOKENS = [/[^\s"'\x60{}]+/g, /(?<![^\s"'\x60{}])(?:[^\s"'\x60{}[\]]|\[(?:[^[\]\s]|\[[^\]\s]*\])*\])+/g];

/**
 * A class's utility: what follows its last variant's `:` outside brackets (`data-[state=open]:`,
 * `[&>svg]:`, `*:` are variants; `text-[length:13px]`'s colon is the value's), with an important
 * mark (`!`, leading or trailing) taken off.
 */
function utilityOf(token) {
  let depth = 0;
  let cut = -1;
  for (let index = 0; index < token.length; index += 1) {
    const char = token[index];
    if (char === "[") {
      depth += 1;
    } else if (char === "]") {
      depth -= 1;
    } else if (char === ":" && depth === 0) {
      cut = index;
    }
  }
  return token.slice(cut + 1).replace(/^!/, "").replace(/!$/, "");
}

/** Whether a class (variants and `!` included) is an off-scale size. */
function isOffScale(token) {
  const utility = utilityOf(token);
  if (!OFF_SCALE.test(utility) || ALLOWED.has(utility)) {
    return false;
  }
  const modifier = /^text-[a-z0-9]+\/(\[[^\]]+\])$/.exec(utility);
  return !(modifier && ALLOWED_MODIFIERS.has(modifier[1]));
}

/** The off-scale size utilities in `text`, each as written (variants and `!` included), in order. */
export function offScale(text) {
  const found = new Map();
  for (const pattern of TOKENS) {
    for (const { 0: token, index } of text.matchAll(pattern)) {
      if (isOffScale(token)) {
        found.set(`${index}:${token}`, { index, token });
      }
    }
  }
  return [...found.values()].toSorted((left, right) => left.index - right.index).map(({ token }) => token);
}

/** The sources in scope: `.ts`/`.tsx` under `dir`, not the tests, not the generated protocol. */
export function sources(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      return entry.name === "generated" ? [] : sources(path);
    }
    return /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
  });
}

/** Every off-scale size utility under `dir`, as `<file>: <token>`. */
export function check(dir) {
  return sources(dir).flatMap((path) => offScale(readFileSync(path, "utf8")).map((token) => `${relative(dir, path)}: ${token}`));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const src = process.argv[2] ?? fileURLToPath(new URL("../src", import.meta.url));
  const found = check(src);
  for (const line of found) {
    console.error(`check-sizes: ${line} is off Tailwind's scale; use a default step (text, tracking, leading, spacing)`);
  }
  if (found.length > 0) {
    process.exit(1);
  }
  console.log("check-sizes: every text, tracking, leading and spacing size is on Tailwind's scale");
}
