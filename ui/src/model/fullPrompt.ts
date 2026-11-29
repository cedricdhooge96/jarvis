/**
 * The full prompt as its editor shows it (user-flow P4 Task 14, D15, the pick S2-A): the engine's frame before the
 * editable text, the text, the frame after it, in the order the agent reads them. The frame marks where the text goes
 * with `{editable}` alone on its line (a requirement of Task 10's frame); a frame without it is all before the text.
 * Every other `{word}` in the frame is a placeholder the engine fills; the text holds none. Pure: no React.
 */
import { bytesOf, MAX_PROMPT } from "./flowLayers";

/** The line of the frame where the editable text goes. */
export const EDITABLE_MARK = "{editable}";

/** The frame before and after the editable text. */
export function splitFrame(frame: string): { before: string; after: string } {
  const lines = frame.split("\n");
  const at = lines.findIndex((line) => line.trim() === EDITABLE_MARK);
  if (at < 0) {
    return { before: frame.trimEnd(), after: "" };
  }
  return { before: lines.slice(0, at).join("\n").trimEnd(), after: lines.slice(at + 1).join("\n").trim() };
}

/** The frame's placeholders, each once, in their order: `{repo}`, `{n}`, `{data}`. */
export function placeholdersOf(frame: string): string[] {
  return [...new Set([...frame.matchAll(/\{[a-z][a-z0-9_]*\}/gi)].map((match) => match[0]).filter((each) => each !== EDITABLE_MARK))];
}

/** A size in KiB with one decimal, rounded up, as the step panel writes it. */
export function kibOf(bytes: number): string {
  return `${Math.ceil((bytes / 1024) * 10) / 10} KiB`;
}

/** The size line: "1.3 KiB of 64 KiB", or over the limit "Too large: 65.1 KiB of 64 KiB" (the pick's change 6). */
export function promptSize(text: string): { words: string; over: boolean; percent: number } {
  const bytes = bytesOf(text);
  const over = bytes > MAX_PROMPT;
  return { words: `${over ? "Too large: " : ""}${kibOf(bytes)} of 64 KiB`, over, percent: Math.min(100, (bytes / MAX_PROMPT) * 100) };
}
