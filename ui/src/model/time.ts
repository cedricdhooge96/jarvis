/* Times, as the page shows them. */
import type { Timestamp } from "../protocol/generated/Timestamp";

/** A timestamp as 24-hour "hh:mm" in the clock of the viewer, or "--:--" without one. */
export function clockTime(isoTimestamp: Timestamp | null | undefined): string {
  if (!isoTimestamp) {
    return "--:--";
  }
  return new Date(isoTimestamp).toLocaleTimeString("en-US", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
}

/**
 * When a history line happened, for the viewer: "hh:mm" on the day of `now`, else the weekday first ("Tue 15:10")
 * within the week, else the date ("Oct 21 15:10"). Lines span days, and a bare clock time reads as out of order.
 */
export function historyTime(iso: Timestamp, now: number = Date.now()): string {
  const at = new Date(iso);
  const dayOf = (date: Date) => date.toLocaleDateString("en-CA");
  if (dayOf(at) === dayOf(new Date(now))) {
    return clockTime(iso);
  }
  const isThisWeek = Math.abs(now - at.getTime()) < 6 * 24 * 3600 * 1000;
  const day = at.toLocaleDateString("en-US", isThisWeek ? { weekday: "short" } : { month: "short", day: "numeric" });
  return `${day} ${clockTime(iso)}`;
}
