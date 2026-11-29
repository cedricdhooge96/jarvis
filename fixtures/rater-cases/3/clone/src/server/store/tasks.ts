export type Task = {
  id: number;
  title: string;
  due: string | null;
  done: boolean;
  archived: boolean;
  createdAt: string;
};

export type Order = "created" | "title";

export function listTasks(db: Db, order: Order = "created"): Task[] {
  const column = order === "title" ? "title" : "created_at";
  return db.all(`SELECT * FROM tasks WHERE archived = 0 ORDER BY ${column}`);
}

export function countTasks(db: Db, where: { done: boolean }): number {
  return db.get("SELECT COUNT(*) AS n FROM tasks WHERE archived = 0 AND done = ?", where.done ? 1 : 0).n;
}

// A task is overdue once its due date is before today.
export function isOverdue(task: Task, today: string): boolean {
  return task.due !== null && !task.done && task.due < today;
}

type Db = {
  all(sql: string, ...args: unknown[]): any[];
  get(sql: string, ...args: unknown[]): any;
};
