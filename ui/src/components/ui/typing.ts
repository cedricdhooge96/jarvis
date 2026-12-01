/**
 * What a text field lets the browser do to the text typed into it (issue #11), shared by `TextField` and `TextArea`:
 * `verbatim` text is read by a machine (a command, a path, a folder, a login, a port, a code, an agent's instructions),
 * so the browser checks no spelling, corrects nothing, capitalises nothing and fills nothing in. A Mac's text field
 * otherwise turns `--` into a long dash and `'` into a curly quote (WebKit makes those replacements only where spell
 * checking is on) and corrects folder names. `prose` keeps the browser's help: a title, a search, a note.
 */
export type Typing = "prose" | "verbatim";

const VERBATIM = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off" } as const;

/** The attributes of `typing`, spread before the caller's own so that a caller may still set one. */
export function typingProps(typing: Typing): typeof VERBATIM | Record<string, never> {
  return typing === "verbatim" ? VERBATIM : {};
}
