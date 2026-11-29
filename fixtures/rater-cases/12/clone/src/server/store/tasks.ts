export type Task = {
  id: number;
  title: string;
  // Who the task is for, written as "Name <email>", or a name alone.
  owner: string;
  due: string | null;
  done: boolean;
  archived: boolean;
  createdAt: string;
};

export function listTasks(db: Db): Task[] {
  return db.all("SELECT * FROM tasks WHERE archived = 0 ORDER BY created_at");
}

export function addTask(db: Db, title: string, owner: string): void {
  db.run("INSERT INTO tasks (title, owner, created_at) VALUES (?, ?, datetime('now'))", title, owner);
}

type Db = {
  all(sql: string, ...args: unknown[]): any[];
  run(sql: string, ...args: unknown[]): void;
};
