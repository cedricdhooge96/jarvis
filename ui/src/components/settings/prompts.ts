/**
 * Reading back the full prompts a `flows` or `myDefaults` doc's layer holds before it goes (user-flow P4 Task 13): the
 * snapshot carries no prompt text, and a newest doc is a whole layer, so a doc that left one out would reset it. Each is
 * read with `prompt.get` and put in the doc; one that cannot be read stops the write, never a reset prompt.
 */
import { filledDoc, type RequestBody } from "../../model/settings/apply";
import { readBackRefusal, type PromptFill } from "../../model/settings/flows";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { PromptView } from "../../protocol/generated/PromptView";
import { errorText, replyError, type Send } from "../send";

/** `doc` with each of `fills` read back and put in, or why one could not be read; `req` names each request. */
export async function withPromptsRead(send: Send, doc: InboxDoc, fills: readonly PromptFill[], req: () => string): Promise<{ ok: true; doc: InboxDoc } | { ok: false; why: string }> {
  let filled = doc;
  for (const fill of fills) {
    let why: string;
    try {
      const reply = await send({ ...fill.request, req: req() });
      const view = reply.result as PromptView | undefined;
      if (reply.ok && typeof view?.editable === "string") {
        // A migrated prompt over 64 KiB would make the engine refuse the whole doc: its editor shortens it first.
        const tooLarge = readBackRefusal(fill, view.editable);
        if (tooLarge !== null) {
          return { ok: false, why: tooLarge };
        }
        filled = filledDoc(filled, fill, view.editable);
        continue;
      }
      why = replyError(reply);
    } catch (error) {
      why = errorText(error);
    }
    return { ok: false, why: `the full prompt of ${fill.what} could not be read back, and this write would reset it (${why})` };
  }
  return { ok: true, doc: filled };
}

/** Each `prompt.get` the full-prompt editor sends, numbered. */
let editorReads = 0;

/** One full prompt read for its editor: its text, its frame and where it comes from, or why it could not be read. */
export async function readPrompt(send: Send, request: Omit<Extract<RequestBody, { type: "prompt.get" }>, "req">): Promise<{ ok: true; view: PromptView } | { ok: false; why: string }> {
  editorReads += 1;
  try {
    const reply = await send({ ...request, req: `prompt-editor-${editorReads}` });
    const view = reply.result as PromptView | undefined;
    return reply.ok && typeof view?.editable === "string" ? { ok: true, view } : { ok: false, why: replyError(reply) };
  } catch (error) {
    return { ok: false, why: errorText(error) };
  }
}
