// The library guard (Plan B, Task 2): `eslint.config.js` forbids raw controls and non-custom
// style properties in component code outside `src/components/ui/`. Each snippet is linted by the
// real config at a real path, so the config's file scope and its exceptions are what is tested.
//
//   node --test scripts/guard.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { ESLint } from "eslint";
import { guardConfig } from "../eslint.config.js";
import { primitivesOf } from "./token-guard.mjs";

const ui = fileURLToPath(new URL("..", import.meta.url));
const eslint = new ESLint({ cwd: ui });
const GUARD_RULES = new Set(["no-restricted-syntax", "jarvis/no-colour-in-model"]);
const INDEX_CSS = readFileSync(join(ui, "src", "index.css"), "utf8");

/** The guard's messages for `code` linted as the file at `path` (relative to `ui/`), by `linter`. */
async function guard(code, path, linter = eslint) {
  const [result] = await linter.lintText(code, { filePath: join(ui, path) });
  return result.messages.filter((message) => GUARD_RULES.has(message.ruleId)).map((message) => message.message);
}

const PRIMITIVE = "use the primitive from components/ui/";
const CUSTOM_ONLY = "style takes custom properties only";

test("a raw button or dialog outside components/ui/ fails", async () => {
  assert.deepEqual(await guard(`export const A = () => <button type="button">Go</button>;`, "src/components/Card.tsx"), [PRIMITIVE]);
  assert.deepEqual(await guard(`export const A = () => <dialog open>Hi</dialog>;`, "src/components/Card.tsx"), [PRIMITIVE]);
  assert.deepEqual(
    await guard(`export const A = () => <><input /><textarea /><select /></>;`, "src/components/deep/Form.tsx"),
    [PRIMITIVE, PRIMITIVE, PRIMITIVE],
  );
});

test("style with a CSS property fails, quoted or not", async () => {
  assert.deepEqual(await guard(`export const A = () => <div style={{ color: "red" }} />;`, "src/components/Card.tsx"), [CUSTOM_ONLY]);
  assert.deepEqual(await guard(`export const A = () => <div style={{ "color": "red" }} />;`, "src/components/Card.tsx"), [CUSTOM_ONLY]);
});

test("style with custom properties only passes", async () => {
  assert.deepEqual(await guard(`export const A = () => <div style={{ "--x": "1px", "--y": "2px" }} />;`, "src/components/Card.tsx"), []);
});

test("the library itself, the tests and the test support may use raw elements", async () => {
  const raw = `export const A = () => <button type="button" style={{ color: "red" }}>Go</button>;`;
  assert.deepEqual(await guard(raw, "src/components/ui/Button.tsx"), []);
  assert.deepEqual(await guard(raw, "src/components/Card.test.tsx"), []);
  assert.deepEqual(await guard(raw, "src/components/ui/Button.test.tsx"), []);
  assert.deepEqual(await guard(raw, "src/components/test-support.tsx"), []);
});

// The token guard (Task 19, `.claude/rules/ui-components.md` Tokens): components read semantic
// tokens, so a primitive colour utility, an arbitrary colour or a primitive `var(--color-…)`
// fails anywhere in `src/` but `index.css`; the model names meanings, never a colour.
const TOKEN = "use a semantic colour token (index.css), not a palette colour or a raw value";
const MEANING = "the model returns a tone (a meaning), never a colour name";

test("a palette utility in a class string fails, in a component, a recipe file or a template", async () => {
  assert.deepEqual(await guard(`export const A = () => <p className="flex text-gold">Hi</p>;`, "src/components/Card.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const A = () => <p className="hover:not-disabled:bg-cyan-tint">Hi</p>;`, "src/components/ui/Button.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "border border-line p-3";`, "src/components/ui/focusRing.ts"), [TOKEN]);
  assert.deepEqual(await guard("const X = 1; export const R = `p-3 ${X} text-muted`;", "src/components/ui/textLine.ts"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "after:bg-slate border-t-red text-field/50";`, "src/components/ui/Switch.tsx"), [TOKEN]);
});

test("the guard's palette is index.css's: a primitive added there is caught with no second edit", async () => {
  const primitives = primitivesOf(INDEX_CSS);
  assert.ok(primitives.includes("gold") && primitives.includes("cyan-tint") && primitives.includes("scrim") && primitives.includes("orange-tint"), primitives.join());
  assert.ok(!primitives.includes("state-question") && !primitives.includes("accent"), "semantic tokens are not primitives");
  // A scratch hue the palette does not hold (orange was this test's until 3c made it the QA plan's).
  const pink = "  --color-pink: #ff8fc8;\n  --color-pink-tint: #2a0f1d;\n";
  const withPink = INDEX_CSS.replace("@theme {\n", `@theme {\n${pink}`);
  const scratch = new ESLint({ cwd: ui, overrideConfigFile: true, overrideConfig: guardConfig(primitivesOf(withPink)) });
  const code = `export const R = "text-pink"; export const S = "bg-pink-tint";`;
  assert.deepEqual(await guard(code, "src/components/ui/Card.tsx", scratch), [TOKEN, TOKEN]);
  // The control: without the scratch primitive, pink is no palette colour of ours.
  assert.deepEqual(await guard(code, "src/components/ui/Card.tsx"), []);
  assert.throws(() => primitivesOf("@theme {}"), /no primitive/);
});

test("Tailwind's variable shorthand for a primitive fails; for a semantic token it passes", async () => {
  assert.deepEqual(await guard(`export const R = "bg-(--color-gold)";`, "src/components/ui/Card.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "fill-(color:--color-red)";`, "src/components/ui/Card.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "before:border-t-(--color-cyan-tint)";`, "src/components/ui/Card.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "bg-(--color-surface-panel) right-(--pop-notch-right)";`, "src/components/ui/Card.tsx"), []);
});

test("every colour utility and every arbitrary colour form fails", async () => {
  for (const cls of ["!text-gold", "drop-shadow-gold", "inset-ring-gold", "inset-shadow-red", "text-shadow-cyan", "ring-offset-field", "bg-[gold]", "text-[oklch(70%_0.1_200)]", "bg-[lab(50%_40_59)]", "shadow-[0_0_4px_tomato]", "[color:rebeccapurple]"]) {
    assert.deepEqual(await guard(`export const R = "${cls}";`, "src/components/ui/Card.tsx"), [TOKEN], cls);
  }
  // Prose that names a colour and an arbitrary value of plain words are not colours.
  const words = `export const R = "[grid-template-areas:'head_controls_stop_settings']"; export const T = "Jarvis waits (red) on CI";`;
  assert.deepEqual(await guard(words, "src/components/ui/Card.tsx"), []);
});

test("an arbitrary colour or a primitive custom property fails", async () => {
  assert.deepEqual(await guard(`export const R = "border-[#1f5a3e]";`, "src/components/ui/QaTest.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "shadow-[0_10px_24px_rgba(0,0,0,0.55)]";`, "src/components/ui/Popover.tsx"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "bg-[linear-gradient(90deg,var(--color-cyan),transparent)]";`, "src/components/ui/chipBox.ts"), [TOKEN]);
  assert.deepEqual(await guard(`export const R = "[color:hsl(0_0%_50%)]";`, "src/components/ui/chipBox.ts"), [TOKEN]);
});

test("semantic utilities, the tone map and words that only look like colours pass", async () => {
  const semantic = `export const R = "border-edge bg-surface-panel text-fg-muted text-state-question bg-state-blocked-tint hover:text-accent-hover outline-focus stroke-success text-md tracking-xl max-w-phone shadow-popover";`;
  assert.deepEqual(await guard(semantic, "src/components/ui/Card.tsx"), []);
  assert.deepEqual(await guard(`export const T = { question: { text: "text-state-question" } };`, "src/components/ui/tones.ts"), []);
  // A class named after a CSS hook, a doc comment and a gate word are not palette utilities.
  assert.deepEqual(await guard(`/** \`.text-field\`, text-gold */\nexport const R = "text-field-x hud-ring-blocked"; export const W = "red";`, "src/components/ui/TextArea.tsx"), []);
});

test("tests may still name palette classes", async () => {
  assert.deepEqual(await guard(`export const R = "text-gold";`, "src/components/Card.test.tsx"), []);
});

test("the model names no colour: in a type, a return or a tone or colour property", async () => {
  assert.deepEqual(await guard(`export type Tone = "green" | "question";`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export function f(): { tone: "gold" | null } { return { tone: null }; }`, "src/model/workspace.ts"), [MEANING]);
  assert.deepEqual(await guard(`export function f(x: boolean) { return x ? "red" : "danger"; }`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export function f() { return "cyan"; }`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export const S = { colour: "muted", line2: "repo" };`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export const c = (r: boolean) => ({ tone: r ? ("red" as const) : ("idle" as const) });`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export const S = { classTone: "slate" };`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export function f(): string { return "gold"; }`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export function f(): "gold" | "question" { return "question"; }`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export type CardTone = "gold" | "permission";`, "src/model/hud.ts"), [MEANING]);
});

test("the model's value tables and fallbacks name no colour", async () => {
  assert.deepEqual(await guard(`export const T: Record<string, string> = { ok: "green" };`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`const T = { ok: "success" }; export function f(w: string) { return T[w as "ok"] ?? "muted"; }`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export function f(w: string) { return w || "cyan"; }`, "src/model/hud.ts"), [MEANING]);
  assert.deepEqual(await guard(`export const L = ["gold", "question"];`, "src/model/hud.ts"), [MEANING]);
});

test("the gate word red and other domain words pass in the model", async () => {
  const gates = `
    type GateWord = "ok" | "red" | "run";
    const GATE_WORDS: readonly GateWord[] = ["ok", "red", "run"];
    const TONES: Record<string, string> = { red: "danger", ok: "success" };
    export function failing(checks: GateWord) { return checks === "red" && "the failing checks"; }
    export function word(): GateWord { return GATE_WORDS[1] ?? "ok"; }
    export function failingWordOfChecks(): GateWord { return "red"; }
    export const failing2 = (): GateWord => (Math.random() > 0.5 ? "red" : "ok");
    export type ChecksFailing = Extract<GateWord, "red">;
    export const kind = { kind: "field" };
    export { TONES };`;
  assert.deepEqual(await guard(gates, "src/model/hud.ts"), []);
});
