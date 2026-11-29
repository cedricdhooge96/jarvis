/** Puts `text` on the clipboard: Copy as text of a batch's report or a Research report. A page with no clipboard says so. */
export function copyText(text: string): Promise<void> {
  return typeof navigator.clipboard?.writeText === "function" ? navigator.clipboard.writeText(text) : Promise.reject(new Error("this page has no clipboard"));
}
