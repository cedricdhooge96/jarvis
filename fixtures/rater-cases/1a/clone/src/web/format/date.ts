// Formats the dates the task list shows.

export function formatDue(due: string): string {
  // `due` is a date-only ISO string, such as "2026-03-14".
  const date = new Date(due);
  return date.toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}
