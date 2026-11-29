/**
 * The Flows tab's requests (user-flow P4 Tasks 11 and 15): the reads `flow.preview`, `flows.compare`, `flows.history`,
 * `flows.export`, `flows.import` and `flows.restore` (a reply only, nothing committed; the engine reads and compares a
 * file or a version, Ruling R9), and the action `flows.save` (D19: a PR, at once). Each resolves its answer or why there
 * is none, in the engine's words.
 */
import type { FlowChange } from "../../protocol/generated/FlowChange";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowPreview } from "../../protocol/generated/FlowPreview";
import type { FlowsChange } from "../../protocol/generated/FlowsChange";
import type { FlowsExport } from "../../protocol/generated/FlowsExport";
import type { FlowsImport } from "../../protocol/generated/FlowsImport";
import type { FlowsSaved } from "../../protocol/generated/FlowsSaved";
import type { FlowVersion } from "../../protocol/generated/FlowVersion";
import type { Request } from "../../protocol/generated/Request";
import { errorText, replyError, type Send } from "../send";

/** An answer, or why there is none. */
export type Read<T> = { ok: true; result: T } | { ok: false; why: string };

/** One repository's flow reads. */
export type FlowReads = {
  preview(flow: FlowId, ref: string): Promise<Read<FlowPreview>>;
  compare(flow: FlowId): Promise<Read<FlowChange[]>>;
  history(): Promise<Read<FlowVersion[]>>;
  exportText(flow: FlowId | null): Promise<Read<FlowsExport>>;
  /** A pasted flow file, read and compared with the flows now by the engine. */
  importFile(text: string): Promise<Read<FlowsImport>>;
  /** What restoring a saved version would change from now. */
  restore(version: string): Promise<Read<FlowsChange>>;
  /** Save to the repository (desktop only): a PR of the repository's own flows. */
  save(): Promise<Read<FlowsSaved>>;
};

/** Each read, numbered. */
let reads = 0;

async function read<T>(send: Send, request: Request): Promise<Read<T>> {
  try {
    const reply = await send(request);
    return reply.ok ? { ok: true, result: reply.result as T } : { ok: false, why: replyError(reply) };
  } catch (error) {
    return { ok: false, why: errorText(error) };
  }
}

/** `repo`'s reads over `send`. */
export function flowReads(send: Send, repo: string): FlowReads {
  const req = () => {
    reads += 1;
    return `flows-read-${reads}`;
  };
  return {
    preview: (flow, ref) => read(send, { type: "flow.preview", req: req(), repo, flow, ref }),
    compare: (flow) => read(send, { type: "flows.compare", req: req(), repo, flow }),
    history: () => read(send, { type: "flows.history", req: req(), repo }),
    exportText: (flow) => read(send, { type: "flows.export", req: req(), repo, flow }),
    importFile: (text) => read(send, { type: "flows.import", req: req(), repo, text }),
    restore: (version) => read(send, { type: "flows.restore", req: req(), repo, version }),
    save: () => read(send, { type: "flows.save", req: req(), repo }),
  };
}
