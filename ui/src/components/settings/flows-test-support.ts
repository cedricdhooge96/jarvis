/**
 * Test-only helpers of the Flows tab's and the step panel's tests: acme/site connected, a taken `flows` doc, the docs
 * the HUD sent, and Settings opened on the tab. Never imported by the HUD.
 */
import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { expect } from "vitest";
import type { GatewayView } from "../../protocol/generated/GatewayView";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { PromptView } from "../../protocol/generated/PromptView";
import type { Request } from "../../protocol/generated/Request";
import planText from "../../../../engine/prompts/plan.md?raw";
import planFrame from "../../../../engine/prompts/plan.frame.md?raw";
import planReviewerText from "../../../../engine/prompts/review-plan.md?raw";
import planReviewerFrame from "../../../../engine/prompts/review-plan.frame.md?raw";
import workerText from "../../../../engine/prompts/worker.md?raw";
import workerFrame from "../../../../engine/prompts/worker.frame.md?raw";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../../model/flowLayers";
import type { FixtureIssue } from "../../transport/fixture";
import { DESKTOP_WINDOW, mountApp, openSettings, resizeWindow, SAMPLES, seeded, unmountAll, type Mounted } from "../test-support";

/** The test page's window as it opened: each test that widened it puts it back. */
const OPENED = [window.innerWidth, window.innerHeight] as const;

/** After each test: unmounted, and the window back to its first size. */
export async function cleanUp(): Promise<void> {
  unmountAll();
  await resizeWindow(OPENED);
}

const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const flowsPage = () => section().querySelector<HTMLElement>("[data-repo-page=flows]")!;

export const NO_ROWS = { install: null, checks: null, parts: null, devServer: null, filesToCopy: null, prTemplate: null, reviewers: null, board: null, permissionMode: null, allowList: null };
export const SITE = { "acme/site": { state: "confirmed" as const, connectedAt: "2026-11-18T09:00:00.000Z", proposal: { setup: NO_ROWS, sources: {}, noTests: false } } };

/** A taken `flows` doc of acme/site with `layer`. */
export const flowsDoc = (layer: FlowLayer, at = "2026-11-18T09:30:00.000Z"): InboxEntry => ({ id: `${Date.parse(at)}-flows-site`, kind: "flows", repo: "acme/site", layer, at, doneAt: at, note: null }) as InboxEntry;

/** A taken `myDefaults` doc with `fields`. */
export const mineDoc = (fields: Record<string, unknown>, at = "2026-11-18T09:20:00.000Z"): InboxEntry => ({ id: `${Date.parse(at)}-myDefaults-a`, kind: "myDefaults", at, doneAt: at, note: null, ...fields }) as InboxEntry;

/** A layer that sets Feature's step 9 to a stronger reviewer and step 7's Your instructions, with step 7's full prompt. */
export const SET_HERE: FlowLayer = {
  ...emptyLayer(),
  flows: {
    feature: {
      ...emptyFlowPatch(),
      steps: {
        implement: { ...emptyPatch(), instructions: "Use the rules in docs/clean-code.md.", prompt: "Implement the issue my way." },
        review: { ...emptyPatch(), options: { kind: "review", reviewers: [{ kind: "claude", class: "c3", effort: null }], blocksOn: ["critical"], fixRounds: 2, focus: null } },
      },
    },
  },
};

/**
 * The engine's `prompt.get` answers the tests read (`PromptView`, `prompt::view`, which `engine/src/domain/prompt/tests.rs`
 * pins), each set by its test with `setReply`: step 7's prompt SET_HERE sets, step 7's and step 5's built-in texts, and
 * a text at My defaults. Example answers in the wire's type, not checked against the engine.
 */
export const IMPLEMENT_SET_HERE = { editable: "Implement the issue my way.", frame: workerFrame, source: "setHere" } satisfies PromptView;
export const IMPLEMENT_BUILT_IN = { editable: workerText, frame: workerFrame, source: "default" } satisfies PromptView;
export const PLAN_BUILT_IN = { editable: planText, frame: planFrame, source: "default" } satisfies PromptView;
export const PLAN_REVIEWER_BUILT_IN = { editable: planReviewerText, frame: planReviewerFrame, source: "default" } satisfies PromptView;
export const promptAt = (editable: string, source: PromptView["source"], frame: string = workerFrame): PromptView => ({ editable, frame, source });
export { planReviewerFrame, workerFrame };

export const flowsDocsSent = (app: Mounted) =>
  app.transport.sent.flatMap((request: Request) => (request.type === "inbox.add" && request.doc.kind === "flows" ? [request.doc as Extract<InboxDoc, { kind: "flows" }>] : []));

/** Settings › Repositories › acme/site › Flows. */
export async function openFlows({
  inbox = [],
  role = "desktop",
  issues,
  more = {},
  gateway,
}: { inbox?: InboxEntry[]; role?: "desktop" | "remote"; issues?: Record<string, FixtureIssue[]>; more?: Record<string, (typeof SITE)["acme/site"]>; gateway?: GatewayView } = {}): Promise<Mounted> {
  // Board 3.6's desktop: the step list and the panel beside it.
  await resizeWindow(DESKTOP_WINDOW);
  const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site", ...Object.keys(more)] }, repos: { ...SITE, ...more }, inbox, ...(issues === undefined ? {} : { issues }) }), role, ...(gateway === undefined ? {} : { gateway }) });
  await openSettings("repositories");
  await waitFor(() => expect(section().querySelector("[data-repo-page=setup]")).toBeTruthy());
  await userEvent.click(within(section()).getByRole("tab", { name: "Flows" }));
  await waitFor(() => expect(flowsPage().hidden).toBe(false));
  return app;
}

