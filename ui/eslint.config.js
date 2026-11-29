import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, globalIgnores } from "eslint/config";
import { noColourInModel, primitivesOf, tokenRules as paletteSelectors } from "./scripts/token-guard.mjs";

/** Tests may name palette classes and colours; the guards below skip them. */
const TESTS = ["**/*.test.{ts,tsx}"];

const LIBRARY_RULES = [
  {
    selector: "JSXOpeningElement[name.name=/^(button|dialog|input|textarea|select)$/]",
    message: "use the primitive from components/ui/",
  },
  {
    selector: 'JSXAttribute[name.name="style"] ObjectExpression > Property[key.type="Identifier"]',
    message: "style takes custom properties only",
  },
  {
    selector: 'JSXAttribute[name.name="style"] ObjectExpression > Property[key.value=/^(?!--)/]',
    message: "style takes custom properties only",
  },
];

// The token guard (Task 19, the Tokens section of `.claude/rules/ui-components.md`), in
// `scripts/token-guard.mjs`: the palette (`--color-<primitive>` in `src/index.css`, read from that
// file) is read by the semantic layer only, so a palette utility, a primitive custom property or
// an arbitrary colour fails in any string of `src/` outside `index.css`; and the model names
// meanings, never a colour (`jarvis/no-colour-in-model`, type-aware, so a word its declared type
// holds, the gate word "red", passes).
const INDEX_CSS = readFileSync(fileURLToPath(new URL("./src/index.css", import.meta.url)), "utf8");
const jarvis = { rules: { "no-colour-in-model": noColourInModel } };

/** The repo's lint config; `primitives` are the palette the token guard forbids outside index.css. */
export function guardConfig(primitives) {
  const tokenRules = paletteSelectors(primitives);
  return defineConfig([
    // ts-rs output is generated from the engine; it is never hand-edited, so never linted.
    globalIgnores(["dist", "src/protocol/generated"]),
    {
      files: ["**/*.{ts,tsx}"],
      extends: [js.configs.recommended, tseslint.configs.recommended, reactHooks.configs.flat.recommended],
      languageOptions: { ecmaVersion: 2023, globals: globals.browser },
    },
    // ESLint replaces a rule's options per matching block rather than merging them, so each block
    // lists every selector that applies to its files.
    {
      files: ["src/**/*.{ts,tsx}"],
      ignores: TESTS,
      rules: { "no-restricted-syntax": ["error", ...tokenRules] },
    },
    // The library guard (`.claude/rules/ui-components.md`): components compose the primitives in
    // `src/components/ui/`, never a raw control, and `style` carries custom properties (`--x`) only.
    // The library, the tests and the test support are the places raw elements may appear.
    {
      files: ["src/**/*.tsx"],
      ignores: ["src/components/ui/**", "src/components/test-support.tsx", ...TESTS],
      rules: { "no-restricted-syntax": ["error", ...LIBRARY_RULES, ...tokenRules] },
    },
    {
      files: ["src/model/**/*.ts"],
      ignores: TESTS,
      languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: fileURLToPath(new URL(".", import.meta.url)) } },
      plugins: { jarvis },
      rules: { "jarvis/no-colour-in-model": "error" },
    },
    {
      files: ["*.config.{js,ts}"],
      extends: [js.configs.recommended],
      languageOptions: { globals: globals.node },
    },
  ]);
}

export default guardConfig(primitivesOf(INDEX_CSS));
