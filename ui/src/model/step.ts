/*
 * The step of the flow an Item's work is on (`item.step`, user-flow spec §9.1), as the HUD reads it. While Jarvis runs
 * the checks (step 8), publishes (step 11: the push, the PR's open) or answers a fix round (its push and replies), the
 * engine keeps the Worker `blocked`: its turn ended, its session is kept for a fix round (`rules::checks_begin`,
 * `publish_begin`, `answers_begin`). So a rule that reads the Worker alone shows a problem where Jarvis acts: the cell,
 * the ring's counts, the hive's order and the PR's next move read `jarvisActs` first (Ruling R47).
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { Item } from "../protocol/generated/Item";

/**
 * Whether Jarvis runs the checks of an Item's commit now: the step is `checks` and the `next` line is the engine's
 * "runs the checks at <sha12>" (`checks::running`). A checks block and the write guard's hold keep the step, not the
 * line, so they are not running.
 */
export function runsTheChecks(item: Pick<Item, "step" | "next">): boolean {
  return item.step === "checks" && (item.next ?? "").startsWith(linesJson.runsTheChecks);
}

/**
 * What holds an Item's next step by the engine's own `next` line (issue #102): the usage hold's `usage above <t> %: <the
 * step> when usage drops` (`rules::usage_hold`) is `USAGE`, the pause's `paused: <the step>` is `PAUSED`; null otherwise.
 * Such a step runs nothing, so it is never Jarvis at work.
 */
export function stepHold(item: Pick<Item, "next">): "USAGE" | "PAUSED" | null {
  const next = item.next ?? "";
  if (next.startsWith(linesJson.usageAbove) && next.endsWith(linesJson.whenUsageDrops)) {
    return "USAGE";
  }
  return next.startsWith(linesJson.paused) ? "PAUSED" : null;
}

/**
 * What Jarvis does on an Item while its Worker waits: its cell's second word under WORKING (board 0.1). Board 0.1 names
 * no word for the QA author's run, so QA PLAN is the HUD's (issue #30), as PUBLISH is.
 */
export type JarvisAct = "CHECKS" | "REVIEW" | "PUBLISH" | "FIXING" | "QA PLAN";

/**
 * The leads of the `next` lines of a review block: "review did not run: <reason>" and "review still finds: <first
 * blocking finding>", the engine's words in `fixtures/hud-lines.json` (Ruling R22, which `review.rs` pins). The block
 * keeps the step `review`, so the line says it is a block, as a checks block's does.
 */
const REVIEW_BLOCKS: readonly string[] = [linesJson.reviewDidNotRun, linesJson.reviewStillFinds];

/**
 * What Jarvis does on an Item now, by the engine's own `next` lines (`fixtures/hud-lines.json`, which `checks.rs`,
 * `publish.rs` and `fix_round.rs` pin): `CHECKS` while it runs the checks ([`runsTheChecks`]); at the step `publish`,
 * `PUBLISH` while it pushes a new branch or opens its PR, and `FIXING` while it pushes a PR's fix round or posts and
 * checks the round's replies. Null otherwise: a publish block and the guard's hold keep the step, not the lines.
 * `REVIEW` while the Review step runs (Ruling R20): the step is `review`, whatever the Worker's state (the engine keeps
 * it `blocked` while the reviewers run), unless a review block holds it: a failed Worker or a block's `next` line, or the
 * usage hold or the pause holds it (`stepHold`, issue #102). `QA PLAN` while the QA author writes the tests after the
 * Worker's `QA:` line (issue #30): the engine's "waits for the QA plan", at any step (a PR's round too). The author's
 * usage hold, its failure and a dev server that did not start write other lines.
 */
export function jarvisActs(item: Pick<Item, "step" | "next" | "pr" | "worker">): JarvisAct | null {
  if (runsTheChecks(item)) {
    return "CHECKS";
  }
  if (item.next === linesJson.waitsForTheQaPlan) {
    return "QA PLAN";
  }
  if (item.step === "review") {
    const next = item.next ?? "";
    // Issue #102: a review the usage hold or the pause holds does not run.
    return item.worker?.state === "failed" || REVIEW_BLOCKS.some((lead) => next.startsWith(lead)) || stepHold(item) !== null ? null : "REVIEW";
  }
  if (item.step !== "publish") {
    return null;
  }
  const next = item.next ?? "";
  if (next === linesJson.answersTheThreads || next === linesJson.checksWhichRepliesLanded) {
    return "FIXING";
  }
  // Issue #128: the PR branch's new commits are fetched for the Worker's merge before the push again.
  if (item.pr && next === linesJson.fetchesThePrBranch) {
    return "FIXING";
  }
  if (next === linesJson.pushesTheBranch || next.startsWith(linesJson.opensAPrFor)) {
    // A PR's push is its fix round's; a new branch's push and open are the publish.
    return item.pr ? "FIXING" : "PUBLISH";
  }
  return null;
}

/** What Jarvis does on an Item's PR now, in the next move's words; null when it does nothing there (`jarvisActs`). */
export function jarvisActText(item: Pick<Item, "step" | "next" | "pr" | "worker">): string | null {
  switch (jarvisActs(item)) {
    case "CHECKS":
      return "Jarvis runs the checks";
    case "REVIEW":
      return "Jarvis reviews the commit";
    case "PUBLISH":
      return "Jarvis opens the PR";
    case "FIXING":
      if (item.next === linesJson.answersTheThreads) {
        return "Jarvis answers the review threads";
      }
      return item.next === linesJson.checksWhichRepliesLanded ? "Jarvis checks which replies landed" : "Jarvis pushes the fix";
    case "QA PLAN":
      return "Jarvis writes the QA plan";
    case null:
      return null;
  }
}

/** Whether an Item's Worker is on a fix round: a failed check's, before the PR too (step 8), or a PR's (step 12). */
export function isFixRound(item: Pick<Item, "step">): boolean {
  return item.step === "fixRound";
}
