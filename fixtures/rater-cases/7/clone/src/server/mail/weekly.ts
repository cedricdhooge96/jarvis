import { countTasks, listTasks } from "../store/tasks";

// The weekly summary email, sent on Monday at the user's chosen hour.
export function weeklyEmail(db: Db, name: string): string {
  const done = countTasks(db, { done: true });
  const lines = [`Hello ${name},`, "", `You finished ${done} tasks this week.`];
  for (const task of listTasks(db).slice(0, 5)) {
    lines.push(`- ${task.title}`);
  }
  return lines.join("\n");
}
