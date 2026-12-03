/* The counts line's time of the last snapshot, so a page that stopped receiving shows it. */
import { clockTime } from "./time";

/** "updated 14:02": when the HUD's latest snapshot arrived (ms), at the minute, in the page's time zone; none before the first. */
export function updatedText(at: number | null): string | null {
  return at === null ? null : `updated ${clockTime(new Date(at).toISOString())}`;
}
