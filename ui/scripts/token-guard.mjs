// The token guard (Task 19, the Tokens section of `.claude/rules/ui-components.md`): its palette,
// read from `src/index.css`, the selectors that keep that palette out of `src/`, and the rule that
// keeps colour names out of the model. `eslint.config.js` wires them; `guard.test.mjs` tests them.

/**
 * The primitive colour names of `css` (`--color-<name>: <value>` whose value is not a `var(`),
 * the palette only the semantic layer may read. A primitive added to `index.css` is guarded with
 * no second edit.
 */
export function primitivesOf(css) {
  const names = [...css.matchAll(/^\s*--color-([a-z0-9-]+):([^;]+);/gm)]
    .filter(([, , value]) => !value.trim().startsWith("var("))
    .map(([, name]) => name);
  if (names.length === 0) {
    throw new Error("token guard: no primitive --color-* found in index.css");
  }
  return names;
}

export const TOKEN_MESSAGE = "use a semantic colour token (index.css), not a palette colour or a raw value";

/** Every utility that takes a colour (Tailwind v4), so `<prefix>-<primitive>` is a palette utility. */
const COLOUR_UTILITIES = [
  "text",
  "bg",
  "border(?:-[trblxyse])?",
  "outline",
  "ring",
  "ring-offset",
  "inset-ring",
  "shadow",
  "inset-shadow",
  "drop-shadow",
  "text-shadow",
  "stroke",
  "fill",
  "placeholder",
  "decoration",
  "caret",
  "accent",
  "divide",
  "from",
  "via",
  "to",
].join("|");

/** The CSS colour functions an arbitrary value could hold. */
const COLOUR_FUNCTIONS = "rgba?|hsla?|hwb|lab|lch|oklab|oklch|color";

/** CSS named colours (`transparent` and `currentColor` are not a palette, so they pass). */
const NAMED_COLOURS =
  "aliceblue|antiquewhite|aqua|aquamarine|azure|beige|bisque|black|blanchedalmond|blue|blueviolet|brown|burlywood|cadetblue|chartreuse|chocolate|coral|cornflowerblue|cornsilk|crimson|cyan|darkblue|darkcyan|darkgoldenrod|darkgray|darkgreen|darkgrey|darkkhaki|darkmagenta|darkolivegreen|darkorange|darkorchid|darkred|darksalmon|darkseagreen|darkslateblue|darkslategray|darkslategrey|darkturquoise|darkviolet|deeppink|deepskyblue|dimgray|dimgrey|dodgerblue|firebrick|floralwhite|forestgreen|fuchsia|gainsboro|ghostwhite|gold|goldenrod|gray|green|greenyellow|grey|honeydew|hotpink|indianred|indigo|ivory|khaki|lavender|lavenderblush|lawngreen|lemonchiffon|lightblue|lightcoral|lightcyan|lightgoldenrodyellow|lightgray|lightgreen|lightgrey|lightpink|lightsalmon|lightseagreen|lightskyblue|lightslategray|lightslategrey|lightsteelblue|lightyellow|lime|limegreen|linen|magenta|maroon|mediumaquamarine|mediumblue|mediumorchid|mediumpurple|mediumseagreen|mediumslateblue|mediumspringgreen|mediumturquoise|mediumvioletred|midnightblue|mintcream|mistyrose|moccasin|navajowhite|navy|oldlace|olive|olivedrab|orange|orangered|orchid|palegoldenrod|palegreen|paleturquoise|palevioletred|papayawhip|peachpuff|peru|pink|plum|powderblue|purple|rebeccapurple|red|rosybrown|royalblue|saddlebrown|salmon|sandybrown|seagreen|seashell|sienna|silver|skyblue|slateblue|slategray|slategrey|snow|springgreen|steelblue|tan|teal|thistle|tomato|turquoise|violet|wheat|white|whitesmoke|yellow|yellowgreen";

/**
 * The selectors that fail a string of `src/` holding the palette: a palette utility (with any
 * variant, `!` either side, a side border or an opacity), a primitive read as a custom property
 * (`var(--color-gold)`, v4's `bg-(--color-gold)` and `fill-(color:--color-red)`), or an arbitrary
 * colour (`[#…]`, a colour function, a named colour inside `[…]`). Strings, never comments.
 */
export function tokenRules(primitives) {
  const names = [...primitives].sort((a, b) => b.length - a.length).join("|");
  const end = "(?![\\w-])";
  const paletteUtility = `(^|[\\s:!])(${COLOUR_UTILITIES})-(${names})${end}`;
  const primitiveProperty = `(var\\(|\\((color:)?)--color-(${names})${end}`;
  const rawColour = `\\[#|(?<![a-z0-9-])(${COLOUR_FUNCTIONS})\\(|\\[[^\\]\\s]*(?<=[\\[_,(:])(${NAMED_COLOURS})(?=[\\]_,)])`;
  const colour = `${paletteUtility}|${primitiveProperty}|${rawColour}`;
  return [
    { selector: `Literal[value=/${colour}/i]`, message: TOKEN_MESSAGE },
    { selector: `TemplateElement[value.raw=/${colour}/i]`, message: TOKEN_MESSAGE },
  ];
}

export const MEANING_MESSAGE = "the model returns a tone (a meaning), never a colour name";

/** The hue names the model may never answer with (the palette's hues, and 3c's orange). */
const HUES = new Set(["gold", "cyan", "red", "green", "slate", "muted", "orange"]);

/** A name that holds a colour or a tone: `tone`, `classTone`, `colour`, `MoveTone`, `CardTone`. */
const TONE_NAME = /(tone|colou?r)$/i;

/** Expressions a value flows through unchanged on its way to where it lands. */
const PASS_THROUGH = new Set(["ConditionalExpression", "LogicalExpression", "TSAsExpression", "TSSatisfiesExpression", "TSNonNullExpression"]);

function nameOf(node) {
  if (!node) {
    return "";
  }
  return node.type === "Identifier" ? node.name : node.type === "Literal" ? String(node.value) : "";
}

/**
 * The model names meanings (`Tone` in `model/types.ts`), never a colour (Ruling 19h, m1 and m3 of
 * the Task 19 review). A hue name fails where it would become an answer:
 * - in a type: a type alias, a property or an `Extract`/`Exclude` named for a tone or a colour,
 *   or an inline literal type with no named type to vouch for it (a return annotation);
 * - as a value: a return, an arrow's body, a property's value, an array element or a variable's
 *   initial value, through `?:`, `??`, `||`, `as` and `satisfies`, unless its declared type
 *   already holds that word (the gate word "red" of a `GateWord`). A property named for a tone or
 *   a colour never takes a hue. A comparison (`checks === "red"`) is never an answer.
 */
export const noColourInModel = {
  meta: {
    type: "problem",
    docs: { description: "the model returns a tone (a meaning), never a colour name" },
    schema: [],
    messages: { colour: MEANING_MESSAGE },
  },
  create(context) {
    const services = context.sourceCode.parserServices;
    const checker = services?.program?.getTypeChecker();

    /** Whether the declared (contextual) type of `node` is a set of words that holds `word`. */
    function declaredTypeHolds(node, word) {
      if (!checker) {
        return false;
      }
      const type = checker.getContextualType(services.esTreeNodeToTSNodeMap.get(node));
      if (!type) {
        return false;
      }
      const members = checker.getNonNullableType(type);
      return (members.isUnion() ? members.types : [members]).some((member) => member.isStringLiteral() && member.value === word);
    }

    /** Whether a literal type sits in a type named for a tone or a colour, or in no named type at all. */
    function typeNamesColour(literalType) {
      let child = literalType;
      let argument = null;
      for (let node = literalType.parent; node; child = node, node = node.parent) {
        switch (node.type) {
          case "TSUnionType":
          case "TSIntersectionType":
          case "TSTypeOperator":
          case "TSArrayType":
          case "TSTupleType":
            continue;
          case "TSTypeParameterInstantiation":
            argument = child;
            continue;
          case "TSTypeReference": {
            // `Extract<GateWord, "red">` names its words through its first argument's type.
            const [first] = node.typeArguments?.params ?? [];
            if (argument === first) {
              continue;
            }
            return TONE_NAME.test(nameOf(first?.typeName));
          }
          case "TSTypeAliasDeclaration":
            return TONE_NAME.test(node.id.name);
          case "TSPropertySignature":
            return TONE_NAME.test(nameOf(node.key));
          case "TSTypeAnnotation":
            if (node.parent.type === "TSPropertySignature") {
              continue;
            }
            // An inline literal type annotating a return, a parameter or a variable: no named type vouches for it.
            return true;
          default:
            return false;
        }
      }
      return false;
    }

    return {
      Literal(node) {
        if (typeof node.value !== "string" || !HUES.has(node.value)) {
          return;
        }
        if (node.parent.type === "TSLiteralType") {
          if (typeNamesColour(node.parent)) {
            context.report({ node, messageId: "colour" });
          }
          return;
        }
        let value = node;
        while (PASS_THROUGH.has(value.parent.type) && value.parent.test !== value) {
          value = value.parent;
        }
        const where = value.parent;
        const isAnswer =
          where.type === "ReturnStatement" ||
          (where.type === "ArrowFunctionExpression" && where.body === value) ||
          (where.type === "Property" && where.value === value) ||
          where.type === "ArrayExpression" ||
          (where.type === "VariableDeclarator" && where.init === value);
        if (!isAnswer) {
          return;
        }
        const isToneProperty = where.type === "Property" && TONE_NAME.test(nameOf(where.key));
        if (isToneProperty || !declaredTypeHolds(node, node.value)) {
          context.report({ node, messageId: "colour" });
        }
      },
    };
  },
};
