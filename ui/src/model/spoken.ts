/* The lines Jarvis says. */

const MAX_CLIP_QUESTIONS = 20;

const SPOKEN_LINES = {
  engaged: "Audio engaged, sir.",
  "answer-sent": "Noted, sir.",
  permission: "Sir, a worker asks your permission.",
  offline: "Sir, Jarvis is offline.",
} as const;

export type SpokenKey = keyof typeof SPOKEN_LINES;

/** The clip key of a fixed spoken line and the sentence the browser voice says without the clip. */
export function spokenLine(key: SpokenKey): { key: SpokenKey; text: string } {
  if (!Object.hasOwn(SPOKEN_LINES, key)) {
    throw new RangeError(`no spoken line for "${key}"`);
  }
  return { key, text: SPOKEN_LINES[key] };
}

/** The line for a batch that is done (board 6.3): it names the batch, so no clip says it; the browser voice does. */
export function batchDoneLine(name: string): { key: null; text: string } {
  return { key: null, text: `Sir, the batch ${name} is done.` };
}

/** The voice clip key for `count` waiting questions, or null when no clip says that number. */
export function announcementKey(count: number): string | null {
  if (count === 0) {
    return "no-decisions";
  }
  return count <= MAX_CLIP_QUESTIONS ? `questions-${count}` : null;
}

/** The sentence spoken for `count` questions that wait for an answer, zero included. */
export function questionAnnouncement(count: number): string {
  if (count === 0) {
    return "Sir, no decisions await.";
  }
  return count === 1 ? "Sir, one question awaits your decision." : `Sir, ${count} questions await your decision.`;
}
